//! Talks to the adapter like an editor. `just guests` compiles the program.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a test stops at the first surprise")]

use std::fs::{self, File};
use std::io::{BufRead, BufReader, PipeReader, PipeWriter, Read, Write, pipe};
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};

use hs_record::{Meta, Options, record};
use hs_vm::{Limits, Module};
use hs_wasi::{Config, Wasi};
use serde_json::{Value, json};

struct Editor {
    to: PipeWriter,
    from: BufReader<PipeReader>,
    adapter: Option<JoinHandle<std::io::Result<()>>>,
    seq: i64,
    /// Events that came before a response
    events: Vec<Value>,
}

impl Editor {
    fn start() -> Self {
        let (input, to) = pipe().unwrap();
        let (from, output) = pipe().unwrap();
        let adapter = Some(thread::spawn(move || hs_dap::run(BufReader::new(input), output)));
        Self { to, from: BufReader::new(from), adapter, seq: 0, events: Vec::new() }
    }

    fn read(&mut self) -> Value {
        let mut header = String::new();
        self.from.read_line(&mut header).unwrap();
        let length = header.trim().strip_prefix("Content-Length: ").unwrap().parse().unwrap();
        let mut body = vec![0; length];
        self.from.read_line(&mut String::new()).unwrap();
        self.from.read_exact(&mut body).unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    fn send(&mut self, command: &str, arguments: Value) {
        self.seq += 1;
        let request =
            json!({ "seq": self.seq, "type": "request", "command": command, "arguments": arguments });
        let text = request.to_string();
        write!(self.to, "Content-Length: {}\r\n\r\n{text}", text.len()).unwrap();
    }

    fn response(&mut self, command: &str) -> Value {
        loop {
            let message = self.read();
            if message["type"] == "response" {
                assert_eq!(message["command"], command);
                return message;
            }
            self.events.push(message);
        }
    }

    fn ask(&mut self, command: &str, arguments: Value) -> Value {
        self.send(command, arguments);
        let response = self.response(command);
        assert_eq!(response["success"], true, "{response}");
        response["body"].clone()
    }

    fn refused(&mut self, command: &str, arguments: Value) -> String {
        self.send(command, arguments);
        let response = self.response(command);
        assert_eq!(response["success"], false, "{response}");
        response["message"].as_str().unwrap().to_owned()
    }

    fn event(&mut self, name: &str) -> Value {
        let event = if self.events.is_empty() { self.read() } else { self.events.remove(0) };
        assert_eq!(event["event"], name, "{event}");
        event["body"].clone()
    }

    /// Moves and gives the reason of the stop, the function and its line.
    fn go(&mut self, command: &str) -> (String, String, u64) {
        self.ask(command, json!({ "threadId": 1 }));
        let stopped = self.event("stopped");
        let (function, line) = self.place();
        (stopped["reason"].as_str().unwrap().to_owned(), function, line)
    }

    fn place(&mut self) -> (String, u64) {
        let stack = self.ask("stackTrace", json!({ "threadId": 1, "startFrame": 0, "levels": 1 }));
        let frame = &stack["stackFrames"][0];
        (frame["name"].as_str().unwrap().to_owned(), frame["line"].as_u64().unwrap())
    }
}

fn guests() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../guests/c")
}

fn recording(folder: &Path) -> PathBuf {
    let path = guests().join("build/O0/ledger.wasm");
    let bytes =
        fs::read(&path).unwrap_or_else(|_| panic!("{} is missing, run `just guests`", path.display()));
    let name = "ledger.wasm".to_owned();
    let meta = Meta {
        name: name.clone(),
        arguments: vec![name.clone()],
        environment: Vec::new(),
        directories: Vec::new(),
        limits: Limits::default(),
    };
    let config =
        Config { output: Box::new(std::io::sink()), errors: Box::new(std::io::sink()), ..Config::new(&name) };
    let mut host = Wasi::new(&Module::new(&bytes).unwrap(), config).unwrap();
    let path = folder.join("ledger.hsr");
    record(&bytes, &meta, &mut host, File::create(&path).unwrap(), Options::default()).unwrap();
    path
}

fn line(text: &str) -> u64 {
    let source = include_str!("../../../guests/c/ledger.c");
    source.lines().position(|line| line.contains(text)).unwrap() as u64 + 1
}

fn named<'v>(variables: &'v Value, name: &str) -> &'v Value {
    variables["variables"].as_array().unwrap().iter().find(|variable| variable["name"] == name).unwrap()
}

#[test]
fn from_the_crash_backwards_to_the_faulty_line() {
    let folder = tempfile::tempdir().unwrap();
    let recording = recording(folder.path());
    let source = guests().join("ledger.c").display().to_string();
    let mut editor = Editor::start();
    assert_eq!(editor.ask("initialize", json!({}))["supportsStepBack"], true);
    assert_eq!(editor.refused("threads", json!({})), "no recording is open");
    let missing = json!({ "recording": folder.path().join("missing.hsr") });
    assert!(editor.refused("launch", missing).contains("missing.hsr"));
    assert!(editor.refused("launch", json!({})).contains("recording"));
    editor.ask("launch", json!({ "recording": recording, "sources": [guests()] }));
    editor.event("initialized");
    let lines = json!([{ "line": line("/* 16 letters */") }, { "line": 9999 }]);
    let set = editor.ask("setBreakpoints", json!({ "source": { "path": source }, "breakpoints": lines }));
    let sixteen = line("open_account(\"travel");
    assert_eq!(
        (&set["breakpoints"][0]["line"], &set["breakpoints"][0]["verified"]),
        (&sixteen.into(), &true.into())
    );
    assert_eq!(set["breakpoints"][1]["verified"], false);
    let other = guests().join("corners.c");
    let set =
        editor.ask("setBreakpoints", json!({ "source": { "path": other }, "breakpoints": [{ "line": 1 }] }));
    assert_eq!(set["breakpoints"][0]["verified"], false);

    // The session begins at the crash.
    editor.ask("configurationDone", json!({}));
    let stopped = editor.event("stopped");
    assert_eq!(stopped["reason"], "exception");
    assert!(stopped["text"].as_str().unwrap().contains("out of bounds memory access"));
    assert_eq!(editor.place(), ("largest_gap".to_owned(), line("llabs(")));
    let stack = editor.ask("stackTrace", json!({ "threadId": 1 }));
    let path = stack["stackFrames"][0]["source"]["path"].as_str().unwrap();
    assert!(!path.starts_with('\\') && Path::new(path).exists(), "{path}");

    // The damaged pointer is a data breakpoint, and the way leads back to it.
    let scopes = editor.ask("scopes", json!({ "frameId": 1 }));
    let variables =
        editor.ask("variables", json!({ "variablesReference": scopes["scopes"][0]["variablesReference"] }));
    let account = named(&variables, "account")["variablesReference"].clone();
    let parts = editor.ask("variables", json!({ "variablesReference": account }));
    assert!(named(&parts, "next")["value"].as_str().unwrap().starts_with("0x21736573"));
    let hover = editor.ask("evaluate", json!({ "expression": "account->next", "frameId": 1 }));
    assert_eq!(hover["result"], named(&parts, "next")["value"]);
    assert!(editor.refused("evaluate", json!({ "expression": "nothing", "frameId": 1 })).contains("nothing"));
    let info = editor.ask("dataBreakpointInfo", json!({ "variablesReference": account, "name": "next" }));
    let data = json!({ "breakpoints": [{ "dataId": info["dataId"] }] });
    assert_eq!(editor.ask("setDataBreakpoints", data)["breakpoints"][0]["verified"], true);
    let fault = ("data breakpoint".to_owned(), "set_label".to_owned(), line("= text[i]"));
    assert_eq!(editor.go("reverseContinue"), fault);
    // Values of the earlier position are gone.
    assert!(editor.refused("variables", json!({ "variablesReference": account })).contains("earlier"));

    // The place is written once per letter, before that at the breakpoint.
    for _ in 0..3 {
        assert_eq!(editor.go("reverseContinue"), fault);
    }
    editor.ask("setDataBreakpoints", json!({ "breakpoints": [] }));
    assert_eq!(editor.go("reverseContinue"), ("breakpoint".to_owned(), "main".to_owned(), sixteen));
    let (_, function, next) = editor.go("next");
    assert!(function == "main" && next > sixteen);
    assert_eq!(editor.go("stepBack"), ("step".to_owned(), "main".to_owned(), sixteen));
    assert_eq!(editor.go("stepIn").1, "open_account");
    assert_eq!(editor.go("stepOut").1, "main");
    assert_eq!(editor.go("continue").0, "exception");
    assert_eq!(editor.go("next").0, "step");

    editor.ask("disconnect", json!({}));
    assert!(editor.adapter.take().unwrap().join().unwrap().is_ok());
}

#[test]
fn the_connection_can_break_at_any_time() {
    let folder = tempfile::tempdir().unwrap();
    let recording = recording(folder.path());
    let mut editor = Editor::start();
    editor.ask("launch", json!({ "recording": recording }));
    editor.event("initialized");
    editor.send("continue", json!({}));
    editor.send("pause", json!({}));
    assert_eq!(editor.response("continue")["success"], true);
    assert_eq!(editor.response("pause")["success"], true);
    editor.event("stopped");
    let Editor { to, from, adapter, .. } = editor;
    drop(to);
    assert!(adapter.unwrap().join().unwrap().is_ok());
    drop(from);
}
