//! The requests of an open session.

use std::fs;
use std::path::Path;

use hs_query::{Cancel, QueryError, Timeline};
use hs_session::{
    Breakpoint, Direction, DoubtView, JumpView, OutcomeView, PartView, PlaceView, Reached, Session,
    SessionError, Step, Subject, VariableView, describe,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::wire::Request;

const THREAD: i64 = 1;
/// The reason of a stop at a data breakpoint
const WRITE: &str = "data breakpoint";

/// Whether a request moves to another tick.
pub(crate) fn moves(command: &str) -> bool {
    direction(command).is_some()
}

fn direction(command: &str) -> Option<Step> {
    Some(match command {
        "continue" => Step::Run,
        "reverseContinue" => Step::RunBack,
        "next" => Step::Line,
        "stepBack" => Step::LineBack,
        "stepIn" => Step::Into,
        "stepOut" => Step::Out,
        _ => return None,
    })
}

pub(crate) struct Debug<'s> {
    session: &'s Session,
    timeline: Timeline<'s>,
    tick: u64,
    /// For each source file of the editor
    breakpoints: Vec<(String, Vec<Breakpoint>)>,
    /// First byte and number of bytes
    watched: Vec<(u32, u32)>,
    /// Whether the last stop was the write at this tick. The next run goes on
    /// after it.
    at_write: bool,
    /// Values that can be opened. The editor knows them by their number and
    /// forgets them when the program moves.
    open: Vec<Vec<PartView>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Lines {
    source: Source,
    #[serde(default)]
    breakpoints: Vec<Line>,
}

#[derive(Deserialize)]
struct Source {
    path: Option<String>,
}

#[derive(Deserialize)]
struct Line {
    line: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Frames {
    #[serde(default)]
    start_frame: usize,
    #[serde(default)]
    levels: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InFrame {
    frame_id: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Opened {
    variables_reference: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Expression {
    expression: String,
    frame_id: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DataInfo {
    variables_reference: Option<usize>,
    name: String,
    frame_id: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Watched {
    breakpoints: Vec<WatchedPlace>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WatchedPlace {
    data_id: String,
}

fn arguments<T: DeserializeOwned>(request: &Request) -> Result<T, String> {
    T::deserialize(&request.arguments).map_err(|error| format!("the request is wrong: {error}"))
}

fn text(error: SessionError) -> String {
    error.to_string()
}

/// Numbers below this belong to frames, the others to values.
const FIRST_VALUE: usize = 1_000_000;

impl<'s> Debug<'s> {
    pub(crate) fn new(session: &'s Session) -> Self {
        Self {
            session,
            timeline: Timeline::new(session.recording()),
            tick: session.recording().end(),
            breakpoints: Vec::new(),
            watched: Vec::new(),
            at_write: false,
            open: Vec::new(),
        }
    }

    /// The event for the first stop.
    pub(crate) fn arrived(&self) -> Value {
        self.stopped("entry", None)
    }

    fn stopped(&self, reason: &str, text: Option<String>) -> Value {
        let mut event = json!({ "reason": reason, "threadId": THREAD, "allThreadsStopped": true });
        if let Some(text) = text {
            event["description"] = text.clone().into();
            event["text"] = text.into();
        } else if self.tick == self.session.recording().end() {
            let trapped = matches!(self.session.overview().outcome, Some(OutcomeView::Trapped { .. }));
            event["reason"] = if trapped { "exception" } else { "pause" }.into();
            event["description"] = self.end().into();
            event["text"] = self.end().into();
        }
        event
    }

    fn end(&self) -> String {
        match self.session.recording().outcome() {
            Some(outcome) => format!("End of the recording: {}", describe(outcome)),
            None => "End of the readable part of the recording".to_owned(),
        }
    }

    /// Moves and describes the stop.
    pub(crate) fn go(&mut self, request: &Request, cancel: &Cancel) -> Value {
        let Some(step) = direction(&request.command) else { return self.stopped("pause", None) };
        let single = request.arguments["granularity"] == "instruction" || self.session.symbols().is_none();
        let run = matches!(step, Step::Run | Step::RunBack);
        let back = matches!(step, Step::LineBack | Step::RunBack);
        // Without lines there are only instructions.
        let step = match step {
            Step::Line if single => Step::Instruction,
            Step::LineBack if single => Step::InstructionBack,
            other => other,
        };
        let result = if step == Step::Into && single {
            Ok(Some(self.tick + 1)
                .filter(|tick| *tick <= self.session.recording().end())
                .map(|tick| (tick, "step")))
        } else if run {
            self.run(back, cancel).map(Some)
        } else {
            let view = self.session.step(&mut self.timeline, step, &[], self.tick, cancel);
            view.map(|view| view.tick.map(|tick| (tick, "step")))
        };
        match result {
            Ok(Some((tick, reason))) => {
                self.tick = tick;
                self.at_write = reason == WRITE;
                self.open.clear();
                let start = (tick == 0).then(|| "Start of the recording".to_owned());
                self.stopped(reason, start)
            }
            Ok(None) => self.stopped("step", Some("There is no such step from here".to_owned())),
            Err(SessionError::Query(QueryError::Cancelled)) => self.stopped("pause", None),
            Err(error) => self.stopped("pause", Some(error.to_string())),
        }
    }

    /// Runs to the nearest breakpoint of any kind.
    fn run(&mut self, back: bool, cancel: &Cancel) -> Result<(u64, &'static str), SessionError> {
        let end = self.session.recording().end();
        let lines: Vec<_> = self.breakpoints.iter().flat_map(|(_, lines)| lines).cloned().collect();
        let step = if back { Step::RunBack } else { Step::Run };
        let JumpView { tick, reached, .. } =
            self.session.step(&mut self.timeline, step, &lines, self.tick, cancel)?;
        let reason = if reached == Reached::Found { "breakpoint" } else { "pause" };
        let mut stop = (tick.unwrap_or(self.tick), reason);
        for (start, length) in self.watched.clone() {
            let subject = Subject::Memory { start, length };
            let next = self.tick + u64::from(self.at_write);
            let (direction, from) =
                if back { (Direction::Back, self.tick) } else { (Direction::Forward, next.min(end)) };
            let found = self.session.ask(&mut self.timeline, &subject, direction, from, cancel)?.tick;
            if let Some(found) = found
                && if back { found > stop.0 || stop.1 == "pause" } else { found < stop.0 }
            {
                stop = (found, WRITE);
            }
        }
        Ok(stop)
    }

    pub(crate) fn answer(&mut self, request: &Request) -> Result<Value, String> {
        match request.command.as_str() {
            "threads" => {
                Ok(json!({ "threads": [{ "id": THREAD, "name": self.session.recording().meta().name }] }))
            }
            "setBreakpoints" => Ok(self.set_breakpoints(&arguments(request)?)),
            "setExceptionBreakpoints" => Ok(json!({ "breakpoints": [] })),
            "stackTrace" => self.stack(&arguments(request)?),
            "scopes" => {
                let InFrame { frame_id } = arguments(request)?;
                Ok(json!({ "scopes": [{
                    "name": "Variables",
                    "presentationHint": "locals",
                    "variablesReference": frame_id,
                    "expensive": false,
                }] }))
            }
            "variables" => self.variables(&arguments(request)?),
            "evaluate" => self.evaluate(&arguments(request)?),
            "dataBreakpointInfo" => self.data_info(&arguments(request)?),
            "setDataBreakpoints" => {
                let Watched { breakpoints } = arguments(request)?;
                let places: Vec<_> = breakpoints.iter().map(|place| parse(&place.data_id)).collect();
                self.watched = places.iter().flatten().copied().collect();
                let answers: Vec<_> =
                    places.iter().map(|place| json!({ "verified": place.is_some() })).collect();
                Ok(json!({ "breakpoints": answers }))
            }
            "exceptionInfo" => {
                Ok(json!({ "exceptionId": self.end(), "breakMode": "unhandled", "description": self.end() }))
            }
            other => Err(format!("{other} is not supported")),
        }
    }

    /// The number of the program's file that the editor calls `path`.
    fn file(&self, path: &str) -> Option<u32> {
        let wanted = fs::canonicalize(path).ok()?;
        let files = self.session.symbols()?.files().len() as u32;
        (0..files).find(|file| self.session.source_path(*file) == Some(&*wanted))
    }

    fn set_breakpoints(&mut self, Lines { source, breakpoints }: &Lines) -> Value {
        let path = source.path.clone().unwrap_or_default();
        let found = self.file(&path).zip(self.session.symbols());
        let found = found.map(|(file, symbols)| (file, symbols, self.session.code_lines(file)));
        let mut set = Vec::new();
        let answers: Vec<_> = breakpoints
            .iter()
            .map(|Line { line }| {
                let Some((file, symbols, code)) = &found else {
                    return json!({
                        "verified": false,
                        "message": "The program was not compiled from this file. Check \"sources\" in the \
                                    launch configuration",
                    });
                };
                // A line without code moves to the next one that has some.
                let Some(line) = code.iter().copied().find(|code| code >= line) else {
                    return json!({ "verified": false, "message": "There is no code after this line" });
                };
                set.push(Breakpoint { file: symbols.file(*file).to_owned(), line });
                json!({ "verified": true, "line": line })
            })
            .collect();
        self.breakpoints.retain(|(other, _)| *other != path);
        self.breakpoints.push((path, set));
        json!({ "breakpoints": answers })
    }

    fn stack(&mut self, Frames { start_frame, levels }: &Frames) -> Result<Value, String> {
        let end = if *levels == 0 { usize::MAX } else { start_frame.saturating_add(*levels) };
        let part = *start_frame..end;
        let found = self.session.stack(&mut self.timeline, self.tick, part, &Cancel::default());
        let (frames, total) = found.map_err(text)?;
        let frames: Vec<_> = frames
            .iter()
            .zip(*start_frame..)
            .map(|(frame, number)| {
                let mut view = json!({
                    "id": number + 1,
                    "name": if frame.inlined { format!("{} (inlined)", frame.function) } else { frame.function.clone() },
                    "line": frame.line.unwrap_or(0),
                    "column": frame.column,
                });
                if let Some((file, symbols)) = frame.file.zip(self.session.symbols()) {
                    let name = symbols.file(file);
                    let short = name.rsplit('/').next().unwrap_or(name);
                    view["source"] = match self.session.source_path(file) {
                        Some(path) => json!({ "name": short, "path": plain(path) }),
                        None => json!({ "name": name, "presentationHint": "deemphasize" }),
                    };
                } else {
                    view["presentationHint"] = "subtle".into();
                }
                view
            })
            .collect();
        Ok(json!({ "stackFrames": frames, "totalFrames": total }))
    }

    fn frame_variables(&mut self, id: usize) -> Result<Vec<VariableView>, String> {
        let frame = id.checked_sub(1).ok_or("there is no such function")?;
        self.session.variables(&mut self.timeline, self.tick, frame, &Cancel::default()).map_err(text)
    }

    fn variables(&mut self, Opened { variables_reference: id }: &Opened) -> Result<Value, String> {
        let shown: Vec<_> = if let Some(value) = id.checked_sub(FIRST_VALUE) {
            let parts = self.open.get(value).ok_or("this value belongs to an earlier position")?.clone();
            parts
                .into_iter()
                .map(|part| self.show(part.name, part.value.text, part.value.parts, None))
                .collect()
        } else {
            let all = self.frame_variables(*id)?;
            all.into_iter()
                .map(|variable| {
                    let text = with_doubt(&variable);
                    self.show(shown_name(&variable), text, variable.value.parts, Some(variable.ty))
                })
                .collect()
        };
        Ok(json!({ "variables": shown }))
    }

    /// `parts` get a number so that the editor can ask for them.
    fn show(&mut self, name: String, text: String, parts: Vec<PartView>, ty: Option<String>) -> Value {
        let reference = self.keep(parts);
        let mut view = json!({ "name": name, "value": text, "variablesReference": reference });
        if let Some(ty) = ty {
            view["type"] = ty.into();
        }
        view
    }

    fn keep(&mut self, parts: Vec<PartView>) -> usize {
        if parts.is_empty() {
            return 0;
        }
        self.open.push(parts);
        FIRST_VALUE + self.open.len() - 1
    }

    fn at(&mut self, id: Option<usize>, path: &str) -> Result<VariableView, String> {
        let frame = id.unwrap_or(1).saturating_sub(1);
        self.session.evaluate(&mut self.timeline, self.tick, frame, path, &Cancel::default()).map_err(text)
    }

    fn evaluate(&mut self, Expression { expression, frame_id }: &Expression) -> Result<Value, String> {
        let found = self.at(*frame_id, expression)?;
        let result = with_doubt(&found);
        let reference = self.keep(found.value.parts);
        Ok(json!({ "result": result, "type": found.ty, "variablesReference": reference }))
    }

    /// Whether the writes to a value can be found. They are looked for in the
    /// memory, where the value is now.
    fn data_info(&mut self, info: &DataInfo) -> Result<Value, String> {
        let subject = match info.variables_reference {
            Some(id) if id >= FIRST_VALUE => {
                let parts =
                    self.open.get(id - FIRST_VALUE).ok_or("this value belongs to an earlier position")?;
                parts.iter().find(|part| part.name == info.name).and_then(|part| part.subject.clone())
            }
            Some(id) if id > 0 => {
                let all = self.frame_variables(id)?;
                all.into_iter()
                    .find(|variable| shown_name(variable) == info.name)
                    .and_then(|found| found.subject)
            }
            _ => {
                let frame = info.frame_id.unwrap_or(1).saturating_sub(1);
                Some(Subject::Variable { frame, path: info.name.clone() })
            }
        };
        let place = match &subject {
            Some(subject) => self
                .session
                .bytes_of(&mut self.timeline, subject, self.tick, &Cancel::default())
                .map_err(text),
            None => Err("it is not certain where this value is here".to_owned()),
        };
        Ok(match place {
            Ok(PlaceView { start, length }) => json!({
                "dataId": format!("{start}:{length}"),
                "description": format!("{} ({length} bytes at {start:#x})", info.name),
                "accessTypes": ["write"],
            }),
            Err(reason) => json!({ "dataId": null, "description": reason }),
        })
    }
}

fn parse(id: &str) -> Option<(u32, u32)> {
    let (start, length) = id.split_once(':')?;
    Some((start.parse().ok()?, length.parse().ok()?))
}

/// Names must be different, or the editor confuses the variables.
fn shown_name(variable: &VariableView) -> String {
    if variable.hidden { format!("{} (hidden)", variable.name) } else { variable.name.clone() }
}

/// The value with a note if it may be wrong.
fn with_doubt(variable: &VariableView) -> String {
    let note = match variable.doubt {
        None => return variable.value.text.clone(),
        Some(DoubtView::Reused) => "the place may hold something else by now",
        Some(DoubtView::Constant) => "the compiler kept only this constant",
        Some(DoubtView::Unset) => "may not be written yet",
    };
    format!("{} ({note})", variable.value.text)
}

/// Windows writes complete paths with a prefix that editors do not know.
fn plain(path: &Path) -> String {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => rest.to_owned(),
        _ => text,
    }
}
