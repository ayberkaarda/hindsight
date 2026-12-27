//! `hindsight state`, `hindsight memory` and `hindsight find`

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use clap::Args;
use hs_query::{Cancel, Position, Scene, Timeline, Watch, frames};
use hs_session::{Call, Direction, Session, SessionError, Sources, Step, Subject, calls, printable};
use hs_symbols::{Symbols, Variable};
use hs_vm::{Module, ValType};

use crate::CliError;
use crate::replay::open;

#[derive(Debug, Args)]
pub(crate) struct State {
    /// The recording
    recording: PathBuf,
    /// Number of executed instructions. The end of the recording by default
    #[arg(long, value_parser = number)]
    at: Option<u64>,
    /// Also show the variables of the source
    #[arg(long)]
    variables: bool,
    /// Also show the parameters and locals of the module
    #[arg(long)]
    locals: bool,
}

#[derive(Debug, Args)]
pub(crate) struct Memory {
    /// The recording
    recording: PathBuf,
    /// Number of executed instructions. The end of the recording by default
    #[arg(long, value_parser = number)]
    at: Option<u64>,
    /// First byte
    #[arg(value_parser = address)]
    address: u32,
    /// Number of bytes
    #[arg(default_value = "64", value_parser = address)]
    length: u32,
}

#[derive(Debug, Args)]
pub(crate) struct Find {
    /// The recording
    recording: PathBuf,
    #[command(flatten)]
    target: Target,
    /// Find the last result before this tick. The end of the recording by
    /// default
    #[arg(long, value_name = "TICK", value_parser = number, conflicts_with = "after")]
    before: Option<u64>,
    /// Find the first result after this tick
    #[arg(long, value_name = "TICK", value_parser = number)]
    after: Option<u64>,
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
struct Target {
    /// A write to the memory
    #[arg(long, value_name = "ADDRESS[:LENGTH]", value_parser = range)]
    memory: Option<(u32, u32)>,
    /// A write to a global
    #[arg(long, value_name = "NUMBER")]
    global: Option<u32>,
    /// A write to a parameter or local of a function that is being executed.
    /// Frame 0 is the innermost one, as `state` shows it
    #[arg(long, value_name = "[FRAME:]NUMBER", value_parser = local)]
    local: Option<(u32, u16)>,
    /// A write to a variable of the source or a part of it, like `list[2].name`
    /// or `node->next`. Frame 0 is the innermost one, as `state` shows it
    #[arg(long, value_name = "[FRAME:]PATH", value_parser = variable)]
    variable: Option<(u32, String)>,
    /// The start of a source line
    #[arg(long, value_name = "FILE:LINE", value_parser = line)]
    line: Option<(String, u32)>,
    /// The previous source line, or the next one with --after. Steps over
    /// called functions
    #[arg(long)]
    step: bool,
    /// The start of a function: its number, its name or a part of the name
    #[arg(long, value_name = "NAME")]
    function: Option<String>,
    /// An instruction, given by its offset in the module file
    #[arg(long, value_name = "OFFSET", value_parser = address)]
    offset: Option<u32>,
    /// The caller of the innermost function
    #[arg(long)]
    caller: bool,
}

fn number(text: &str) -> Result<u64, String> {
    let digits = text.replace('_', "");
    let result = match digits.strip_prefix("0x") {
        Some(digits) => u64::from_str_radix(digits, 16),
        None => digits.parse(),
    };
    result.map_err(|error| error.to_string())
}

fn address(text: &str) -> Result<u32, String> {
    number(text)?.try_into().map_err(|_| "the number needs more than 32 bits".to_owned())
}

fn range(text: &str) -> Result<(u32, u32), String> {
    let (start, length) = text.split_once(':').unwrap_or((text, "1"));
    match (address(start)?, address(length)?) {
        (_, 0) => Err("the range is empty".to_owned()),
        range => Ok(range),
    }
}

fn local(text: &str) -> Result<(u32, u16), String> {
    let (frame, index) = text.split_once(':').unwrap_or(("0", text));
    Ok((address(frame)?, index.parse::<u16>().map_err(|error| error.to_string())?))
}

fn variable(text: &str) -> Result<(u32, String), String> {
    match text.split_once(':') {
        Some((frame, path)) if !path.starts_with(':') => Ok((address(frame)?, path.to_owned())),
        _ => Ok((0, text.to_owned())),
    }
}

fn line(text: &str) -> Result<(String, u32), String> {
    let (file, line) = text.rsplit_once(':').ok_or("expected FILE:LINE")?;
    Ok((file.to_owned(), address(line)?))
}

pub(crate) fn state(options: &State) -> Result<(), CliError> {
    let session = session(&options.recording)?;
    let (recording, symbols) = (session.recording(), session.symbols());
    if options.variables {
        session.need_symbols()?;
    }
    let mut timeline = Timeline::new(recording);
    let replay = timeline.seek(options.at.unwrap_or(recording.end()), &Cancel::default())?;
    let mut text = format!("tick {} of {}\n", replay.tick(), recording.end());
    let module = recording.module();
    let positions = frames(&replay.program);
    for (number, call) in calls(module, symbols, &positions).iter().enumerate() {
        text.push_str(&format!("#{number:<3} {}\n", describe_call(call, module, symbols)));
        if let (true, Some(symbols), Some(frame)) = (options.variables, symbols, &call.frame) {
            let scene = Scene::new(&replay.program, call.position);
            for variable in scene.address().map(|at| symbols.variables(at, frame, &scene)).unwrap_or_default()
            {
                text.push_str(&format!("       {}\n", describe(&variable)));
            }
        }
        if options.locals && !call.is_inlined() {
            let position = call.position;
            for (index, value) in values(module, position).iter().enumerate() {
                let kind = if index < usize::from(position.parameters) { "parameter" } else { "local" };
                text.push_str(&format!("       {kind} {index} = {value}\n"));
            }
        }
    }
    print(&text)
}

/// Opens a recording. The text of the source files is not needed here.
fn session(path: &Path) -> Result<Session, CliError> {
    Ok(Session::new(open(path)?, &Sources::default()))
}

/// The function, its line and its instruction.
fn describe_call(call: &Call<'_>, module: &Module, symbols: Option<&Symbols>) -> String {
    let Some((frame, symbols)) = call.frame.as_ref().zip(symbols) else {
        return place(module, call.position);
    };
    let line = frame.line.map(|line| format!("  {}:{}", symbols.file(line.file), line.line));
    let name = printable(&format!("{}{}", frame.name, line.unwrap_or_default()));
    if frame.inlined {
        format!("{name}  inlined")
    } else {
        format!("{name}  {}", code(module, call.position))
    }
}

fn describe(variable: &Variable) -> String {
    let Variable { name, ty, value, .. } = variable;
    let kind = if variable.parameter { "parameter " } else { "" };
    let hidden = if variable.hidden { "  (hidden by another one)" } else { "" };
    let doubt = variable.doubt.map(|doubt| format!("  ({doubt})")).unwrap_or_default();
    printable(&format!("{kind}{name}: {ty} = {value}{hidden}{doubt}"))
}

pub(crate) fn memory(options: &Memory) -> Result<(), CliError> {
    let recording = open(&options.recording)?;
    let mut timeline = Timeline::new(&recording);
    let replay = timeline.seek(options.at.unwrap_or(recording.end()), &Cancel::default())?;
    let memory = replay.program.machine.store.memory(0);
    let Some(Ok(bytes)) = memory.map(|memory| memory.slice(options.address, options.length)) else {
        let size = memory.map_or(0, |memory| memory.bytes().len());
        return Err(CliError::Question(format!("the memory has {size:#x} bytes at this tick")));
    };
    let mut out = io::stdout().lock();
    for (row, line) in bytes.chunks(16).enumerate() {
        let hex: Vec<String> = line.iter().map(|byte| format!("{byte:02x}")).collect();
        let shown = |byte: &u8| if (0x20..0x7f).contains(byte) { char::from(*byte) } else { '.' };
        let text: String = line.iter().map(shown).collect();
        let address = u64::from(options.address) + row as u64 * 16;
        writeln!(out, "{address:08x}  {:47}  {text}", hex.join(" ")).map_err(CliError::Output)?;
    }
    Ok(())
}

pub(crate) fn find(options: &Find) -> Result<(), CliError> {
    let session = session(&options.recording)?;
    let recording = session.recording();
    let module = recording.module();
    let cancel = Cancel::default();
    let mut timeline = Timeline::new(recording);
    let tick = options.after.or(options.before).unwrap_or(recording.end());
    let forward = options.after.is_some();

    let target = &options.target;
    let none = || CliError::Question("nothing was found".to_owned());
    if target.step || target.caller {
        let step = match (target.step, forward) {
            (true, false) => Step::LineBack,
            (true, true) => Step::Line,
            (false, false) => Step::OutBack,
            (false, true) => Step::Out,
        };
        let found = session.step(&mut timeline, step, &[], tick, &cancel)?;
        if target.caller {
            let caller = found.tick.ok_or(SessionError::NoFrame(tick))?;
            eprintln!("{} segments replayed, {} skipped", found.replayed.len(), found.skipped);
            return show(&session, &mut timeline, caller);
        }
        return show(&session, &mut timeline, found.tick.ok_or_else(none)?);
    }
    let subject = if let Some((start, length)) = target.memory {
        Some(Subject::Memory { start, length })
    } else if let Some(index) = target.global {
        Some(Subject::Global { index })
    } else if let Some((frame, path)) = &target.variable {
        let (frame, path) = (*frame as usize, path.clone());
        let found = session.variable(&mut timeline, tick, frame, &path, &cancel)?;
        eprintln!("{}", describe(&found));
        Some(Subject::Variable { frame, path })
    } else {
        target.local.map(|(frame, index)| Subject::Local { frame: frame as usize, index })
    };
    let answer = if let Some(subject) = subject {
        let direction = if forward { Direction::Forward } else { Direction::Back };
        session.ask(&mut timeline, &subject, direction, tick, &cancel)?
    } else {
        let code = if let Some(name) = &target.function {
            functions(module, session.symbols(), name)?
                .into_iter()
                .map(|index| module.functions()[index].code.start)
                .collect()
        } else if let Some(offset) = target.offset {
            vec![instruction(module, offset)?]
        } else if let Some((file, line)) = &target.line {
            session.line_start(file, *line)?
        } else {
            Vec::new()
        };
        let watch = Watch::Code(code);
        // A place is a state, and the state at `tick` itself is not after it.
        // A write is an instruction, and the next one is executed at `tick`.
        match forward {
            true if tick >= recording.end() => {
                return Err(CliError::Question("nothing comes after the end of the recording".to_owned()));
            }
            true => session.after(&mut timeline, &watch, tick, &cancel)?.into(),
            false => timeline.last(&watch, tick, &cancel)?.into(),
        }
    };
    eprintln!("{} segments replayed, {} skipped", answer.replayed.len(), answer.skipped);
    show(&session, &mut timeline, answer.tick.ok_or_else(none)?)
}

/// Shows where the program is at a tick.
fn show(session: &Session, timeline: &mut Timeline<'_>, tick: u64) -> Result<(), CliError> {
    let module = session.recording().module();
    let positions = frames(&timeline.seek(tick, &Cancel::default())?.program);
    let innermost = positions.last().into_iter();
    let calls =
        innermost.flat_map(|position| calls(module, session.symbols(), std::slice::from_ref(position)));
    let mut text = format!("tick {tick}\n");
    for call in calls {
        text.push_str(&format!("{}\n", describe_call(&call, module, session.symbols())));
    }
    print(&text)
}

fn print(text: &str) -> Result<(), CliError> {
    io::stdout().lock().write_all(text.as_bytes()).map_err(CliError::Output)
}

fn name(module: &Module, function: u32) -> String {
    module.function_name(function).map_or_else(|| format!("function {function}"), printable)
}

/// The name of a function, the offset of its instruction and the instruction.
fn place(module: &Module, position: &Position) -> String {
    format!("{}  {}", name(module, position.function), code(module, position))
}

fn code(module: &Module, position: &Position) -> String {
    let instruction = module.code().get(position.pc as usize).map(ToString::to_string).unwrap_or_default();
    let offset = module.offset(position.pc).unwrap_or_default();
    format!("{offset:#x}  {instruction}")
}

fn values(module: &Module, position: &Position) -> Vec<String> {
    let defined = (position.function - module.imported_funcs()) as usize;
    let types = module.functions()[defined].local_types();
    let shown = |(ty, value): (ValType, &u64)| match ty {
        ValType::I32 => (*value as i32).to_string(),
        ValType::I64 => (*value as i64).to_string(),
        ValType::F32 => f32::from_bits(*value as u32).to_string(),
        ValType::F64 => f64::from_bits(*value).to_string(),
        _ => match value.checked_sub(1) {
            Some(address) => format!("reference {address}"),
            None => "null".to_owned(),
        },
    };
    types.zip(&position.locals).map(shown).collect()
}

/// The positions of the functions with a body that have a name, ascending. More
/// than one can have the same name. Names of the source count, which `state`
/// shows, and those of the module.
fn functions(module: &Module, symbols: Option<&Symbols>, wanted: &str) -> Result<Vec<usize>, CliError> {
    let imported = module.imported_funcs();
    let count = module.functions().len();
    if let Ok(number) = wanted.parse::<u32>() {
        let defined = number.checked_sub(imported).map(|defined| defined as usize);
        return defined
            .filter(|defined| *defined < count)
            .map(|defined| vec![defined])
            .ok_or_else(|| CliError::Question(format!("function {number} has no code in the module")));
    }
    let source = |index: usize| {
        let start = module.functions()[index].code.start;
        symbols?.name_at(hs_query::address(module, start)?)
    };
    let names: Vec<(usize, Vec<String>)> = (0..count)
        .map(|index| {
            let own = module.function_name(imported + index as u32).map(str::to_owned);
            (index, source(index).into_iter().chain(own).collect())
        })
        .collect();
    let with = |fits: &dyn Fn(&str) -> bool| {
        names.iter().filter(|(_, names)| names.iter().any(|name| fits(name))).collect::<Vec<_>>()
    };
    let equal = with(&|name| name == wanted);
    if !equal.is_empty() {
        return Ok(equal.into_iter().map(|(index, _)| *index).collect());
    }
    let matching = with(&|name| name.contains(wanted));
    match matching[..] {
        [(index, _)] => Ok(vec![*index]),
        [] => Err(CliError::Question(format!("no function has {wanted} in its name"))),
        _ => {
            let shown: Vec<_> = matching
                .iter()
                .take(8)
                .map(|(index, names)| {
                    let name = names.first().map(|name| printable(name)).unwrap_or_default();
                    format!("\n  {} {name}", imported + *index as u32)
                })
                .collect();
            let count = matching.len();
            Err(CliError::Question(format!(
                "{count} functions have {wanted} in their name:{}",
                shown.concat()
            )))
        }
    }
}

/// The internal instruction made from the one at an offset in the module file.
fn instruction(module: &Module, offset: u32) -> Result<u32, CliError> {
    let function = module.functions().iter().find(|function| function.body.contains(&offset));
    let Some(function) = function else {
        return Err(CliError::Question(format!("there is no code at offset {offset:#x}")));
    };
    let known = || function.code.clone().filter_map(|pc| Some((module.offset(pc)?, pc)));
    if let Some((_, pc)) = known().find(|(found, _)| *found == offset) {
        return Ok(pc);
    }
    // Many instructions become part of another one, which can be in another
    // branch. Taking the next one would be a guess.
    let near = [
        known().map(|(found, _)| found).filter(|found| *found < offset).max(),
        known().map(|(found, _)| found).filter(|found| *found > offset).min(),
    ];
    let near: Vec<_> = near.iter().flatten().map(|found| format!("{found:#x}")).collect();
    Err(CliError::Question(format!(
        "no instruction of its own belongs to offset {offset:#x}. The nearest ones are at {}",
        near.join(" and ")
    )))
}
