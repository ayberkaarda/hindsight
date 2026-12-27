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

    /// Whether the editor shows the error of a request in a window of its own.
    fn alarms(&mut self, command: &str, arguments: Value) -> bool {
        self.send(command, arguments);
        self.response(command)["body"]["error"]["showUser"].as_bool().unwrap()
    }

    fn event(&mut self, name: &str) -> Value {
        let event = if self.events.is_empty() { self.read() } else { self.events.remove(0) };
        assert_eq!(event["event"], name, "{event}");
        event["body"].clone()
    }

    /// Opens a recording and waits at its end.
    fn open(recording: &Path) -> Self {
        let mut editor = Self::start();
        editor.ask("launch", json!({ "recording": recording, "sources": [guests()] }));
        editor.event("initialized");
        editor.ask("configurationDone", json!({}));
        editor.event("stopped");
        editor
    }

    fn watch(&mut self, places: &[&str]) {
        let places: Vec<_> = places.iter().map(|place| json!({ "dataId": place })).collect();
        self.ask("setDataBreakpoints", json!({ "breakpoints": places }));
    }

    fn instruction(&mut self, command: &str) -> (String, u64) {
        self.ask(command, json!({ "threadId": 1, "granularity": "instruction" }));
        self.event("stopped");
        self.place()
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
        // Nothing is being executed after the program has returned.
        let frame = &stack["stackFrames"][0];
        (frame["name"].as_str().unwrap_or_default().to_owned(), frame["line"].as_u64().unwrap_or_default())
    }
}

fn guests() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../guests/c")
}

fn recording(folder: &Path) -> PathBuf {
    c_program(folder, "ledger")
}

fn c_program(folder: &Path, name: &str) -> PathBuf {
    let path = guests().join("build/O0").join(name).with_extension("wasm");
    let bytes =
        fs::read(&path).unwrap_or_else(|_| panic!("{} is missing, run `just guests`", path.display()));
    record_program(folder, &bytes)
}

fn record_program(folder: &Path, bytes: &[u8]) -> PathBuf {
    let name = "program.wasm".to_owned();
    let meta = Meta {
        name: name.clone(),
        arguments: vec![name.clone()],
        environment: Vec::new(),
        directories: Vec::new(),
        limits: Limits::default(),
    };
    let config =
        Config { output: Box::new(std::io::sink()), errors: Box::new(std::io::sink()), ..Config::new(&name) };
    let mut host = Wasi::new(&Module::new(bytes).unwrap(), config).unwrap();
    let path = folder.join("program.hsr");
    record(bytes, &meta, &mut host, File::create(&path).unwrap(), Options::default()).unwrap();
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
    assert!(editor.alarms("launch", json!({})));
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
    // Moving the mouse over any word asks for its value.
    assert!(!editor.alarms("evaluate", json!({ "expression": "nothing", "frameId": 1 })));
    let info = editor.ask("dataBreakpointInfo", json!({ "variablesReference": account, "name": "next" }));
    let data = json!({ "breakpoints": [{ "dataId": info["dataId"] }] });
    assert_eq!(editor.ask("setDataBreakpoints", data)["breakpoints"][0]["verified"], true);
    let fault = ("data breakpoint".to_owned(), "set_label".to_owned(), line("= text[i]"));
    assert_eq!(editor.go("reverseContinue"), fault);
    // Values of the earlier position are gone.
    assert!(editor.refused("variables", json!({ "variablesReference": account })).contains("earlier"));
    assert!(!editor.alarms("variables", json!({ "variablesReference": account })));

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

/// Without debug information there are only instructions.
#[test]
fn every_write_stops_a_run_once() {
    let text = r#"(module
        (memory (export "memory") 1)
        (func $write
            (i32.store (i32.const 72) (i32.const 1))
            (i32.store (i32.const 76) (i32.const 2))
            (i32.store (i32.const 72) (i32.const 3)))
        (func $main (export "_start")
            (call $write)
            (i32.store (i32.const 80) (i32.const 4))))"#;
    let folder = tempfile::tempdir().unwrap();
    let mut editor = Editor::open(&record_program(folder.path(), &wat::parse_str(text).unwrap()));
    editor.watch(&["72:4", "80:4", "76:4"]);
    let stops = |editor: &mut Editor, command: &str| {
        std::iter::from_fn(|| {
            let (reason, function, _) = editor.go(command);
            (reason == "data breakpoint").then_some(function)
        })
        .take(10)
        .collect::<Vec<_>>()
    };
    assert_eq!(stops(&mut editor, "reverseContinue"), ["main", "write", "write", "write"]);
    assert_eq!(stops(&mut editor, "continue"), ["write", "write", "write", "main"]);

    // A step can also lead to a write, and then the run has not stopped there.
    editor.watch(&["80:4"]);
    assert_eq!(editor.go("reverseContinue").0, "data breakpoint");
    editor.instruction("stepBack");
    editor.instruction("next");
    assert_eq!(editor.go("continue").0, "data breakpoint");
    assert_eq!(editor.go("continue").0, "pause");

    // Over the call, into it and out of it
    editor.watch(&[]);
    assert_eq!(editor.go("reverseContinue").1, "main");
    editor.watch(&["76:4"]);
    assert_eq!(editor.go("continue").1, "write");
    assert_eq!(editor.go("stepOut").1, "main");
    assert_eq!(editor.go("stepBack").1, "main");
    let mut inside = editor.go("stepIn").1;
    if inside == "main" {
        inside = editor.go("stepIn").1;
    }
    assert_eq!(inside, "write");
    assert_eq!(editor.go("next").1, "write");
}

#[test]
fn a_deep_call_stack_is_complete() {
    let text = r#"(module
        (func $deeper (param i32)
            (if (i32.eqz (local.get 0)) (then unreachable))
            (call $deeper (i32.sub (local.get 0) (i32.const 1))))
        (func $main (export "_start") (call $deeper (i32.const 500))))"#;
    let folder = tempfile::tempdir().unwrap();
    let mut editor = Editor::open(&record_program(folder.path(), &wat::parse_str(text).unwrap()));
    let mut part = |start: usize, levels: usize| {
        let range = json!({ "threadId": 1, "startFrame": start, "levels": levels });
        let stack = editor.ask("stackTrace", range);
        let frames = stack["stackFrames"].as_array().unwrap().clone();
        assert_eq!(stack["totalFrames"], 502);
        let names: Vec<_> = frames.iter().map(|frame| frame["name"].as_str().unwrap().to_owned()).collect();
        assert!(frames.iter().zip(start + 1..).all(|(frame, id)| frame["id"] == id));
        (names.len(), names.last().cloned().unwrap_or_default())
    };
    assert_eq!(part(0, 20), (20, "deeper".to_owned()));
    assert_eq!(part(490, 20), (12, "main".to_owned()));
    assert_eq!(part(0, 0), (502, "main".to_owned()));
    assert_eq!(part(600, 20).0, 0);
    let variables = editor.ask("variables", json!({ "variablesReference": 501 }));
    assert_eq!(variables["variables"][0]["value"], "500");
}

#[test]
fn values_that_cannot_be_watched() {
    let folder = tempfile::tempdir().unwrap();
    let mut editor = Editor::open(&c_program(folder.path(), "places"));
    let file = guests().join("places.c");
    let source = include_str!("../../../guests/c/places.c");
    let line = |text: &str| source.lines().position(|line| line.contains(text)).unwrap() as u64 + 1;
    let set = |editor: &mut Editor, text: &str| {
        let lines = json!([{ "line": line(text) }]);
        editor.ask("setBreakpoints", json!({ "source": { "path": file }, "breakpoints": lines }));
    };
    set(&mut editor, "own += 2;");
    // A new set of breakpoints replaces the old one.
    set(&mut editor, "value++;");
    assert_eq!(editor.go("reverseContinue"), ("breakpoint".to_owned(), "main".to_owned(), line("value++;")));
    let variables = editor.ask("variables", json!({ "variablesReference": 1 }));
    assert_eq!(named(&variables, "value")["value"], "4");
    assert_eq!(named(&variables, "value (hidden)")["value"], "11");
    let mut watch = |reference: &Value, name: &str| {
        editor.ask("dataBreakpointInfo", json!({ "variablesReference": reference, "name": name }))["dataId"]
            .clone()
    };
    assert!(watch(&1.into(), "value").is_string());
    assert!(watch(&1.into(), "value (hidden)").is_null());
    let counter = named(&variables, "counter")["variablesReference"].clone();
    assert!(watch(&counter, "count").is_string());
    // The other bits of the byte belong to the neighbour.
    assert!(watch(&counter, "low").is_null() && watch(&counter, "high").is_null());
    // An instruction is less than a line.
    assert_eq!(editor.instruction("next").1, line("value++;"));
}

#[test]
fn a_pause_ends_a_run() {
    let text = r#"(module
        (memory (export "memory") 1)
        (func $main (export "_start") (local i32)
            (loop
                (i32.store (i32.const 64) (local.get 0))
                (local.set 0 (i32.add (local.get 0) (i32.const 1)))
                (br_if 0 (i32.lt_u (local.get 0) (i32.const 100000000))))
            unreachable))"#;
    let folder = tempfile::tempdir().unwrap();
    let mut editor = Editor::open(&record_program(folder.path(), &wat::parse_str(text).unwrap()));
    assert_eq!(editor.go("reverseContinue").0, "pause");
    // The program never writes there, but near it.
    editor.watch(&["80:4"]);
    // The first run waits in the queue before the pause arrives.
    editor.send("continue", json!({}));
    editor.send("continue", json!({}));
    editor.send("pause", json!({}));
    for command in ["continue", "continue", "pause"] {
        assert_eq!(editor.response(command)["success"], true);
    }
    for _ in 0..2 {
        // At the end of the recording it would be the failure of the program.
        assert_eq!(editor.event("stopped")["reason"], "pause");
    }
    editor.watch(&[]);
    assert_eq!(editor.go("continue").0, "exception");
}
