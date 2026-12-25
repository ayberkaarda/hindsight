//! `hindsight state`, `hindsight memory` and `hindsight find`

use std::io::{self, Write};
use std::path::PathBuf;

use clap::Args;
use hs_query::{Cancel, Position, Scene, Timeline, Watch, address as address_of, frames, instructions};
use hs_record::Recording;
use hs_symbols::{Doubt, Frame, Owner, Place, Symbols, Variable};
use hs_vm::{Module, ValType};

use crate::CliError;
use crate::replay::{open, printable};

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
    let recording = open(&options.recording)?;
    let symbols = symbols(&recording);
    if options.variables && symbols.is_none() {
        return Err(no_symbols());
    }
    let mut timeline = Timeline::new(&recording);
    let replay = timeline.seek(options.at.unwrap_or(recording.end()), &Cancel::default())?;
    let mut text = format!("tick {} of {}\n", replay.tick(), recording.end());
    let module = recording.module();
    let positions = frames(&replay.program);
    for (number, call) in calls(module, symbols.as_ref(), &positions).iter().enumerate() {
        text.push_str(&format!("#{number:<3} {}\n", call.describe(module, symbols.as_ref())));
        if let (true, Some(symbols), Some(frame)) = (options.variables, &symbols, &call.frame) {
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

/// The debug information. A program can be used without it.
fn symbols(recording: &Recording) -> Option<Symbols> {
    Symbols::new(recording.module_bytes()).unwrap_or_else(|error| {
        tracing::warn!(%error, "the debug information of the program is damaged");
        None
    })
}

fn no_symbols() -> CliError {
    CliError::Question("the program has no debug information. Compile it with `-g`".to_owned())
}

/// A function of the source that is being executed.
struct Call<'a> {
    position: &'a Position,
    /// Position of the function in the module on the stack; 0 is the outermost
    /// one. Inlined functions have the number of the function around them.
    index: usize,
    /// Nothing if there is no debug information about the function
    frame: Option<Frame>,
}

/// The functions that are being executed, innermost first, with the inlined
/// ones.
fn calls<'a>(module: &Module, symbols: Option<&Symbols>, positions: &'a [Position]) -> Vec<Call<'a>> {
    let mut all = Vec::new();
    for (index, position) in positions.iter().enumerate().rev() {
        let frames = symbols.zip(address_of(module, position.pc));
        let frames = frames.map(|(symbols, address)| symbols.frames(address)).unwrap_or_default();
        if frames.is_empty() {
            all.push(Call { position, index, frame: None });
        }
        all.extend(frames.into_iter().map(|frame| Call { position, index, frame: Some(frame) }));
    }
    all
}

impl Call<'_> {
    fn is_inlined(&self) -> bool {
        self.frame.as_ref().is_some_and(|frame| frame.inlined)
    }

    /// The function, its line and its instruction.
    fn describe(&self, module: &Module, symbols: Option<&Symbols>) -> String {
        let Some((frame, symbols)) = self.frame.as_ref().zip(symbols) else {
            return place(module, self.position);
        };
        let line = frame.line.map(|line| format!("  {}:{}", symbols.file(line.file), line.line));
        let name = printable(&format!("{}{}", frame.name, line.unwrap_or_default()));
        if frame.inlined {
            format!("{name}  inlined")
        } else {
            format!("{name}  {}", code(module, self.position))
        }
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
    let recording = open(&options.recording)?;
    let module = recording.module();
    let symbols = symbols(&recording);
    let cancel = Cancel::default();
    let mut timeline = Timeline::new(&recording);
    let tick = options.after.or(options.before).unwrap_or(recording.end());

    let target = &options.target;
    let none = || CliError::Question("nothing was found".to_owned());
    if target.step {
        let symbols = symbols.as_ref().ok_or_else(no_symbols)?;
        let found = match options.after {
            Some(tick) => timeline.next_line(symbols, tick, &cancel)?,
            None => timeline.previous_line(symbols, tick, &cancel)?,
        };
        return show(&mut timeline, Some(symbols), found.ok_or_else(none)?);
    }
    // The function whose call the place belongs to
    let mut variable = None;
    let watch = if let Some((start, length)) = target.memory {
        Watch::Memory { memory: 0, start, length }
    } else if let Some(index) = target.global {
        Watch::Global(index)
    } else if let Some(name) = &target.function {
        let starts = functions(module, name)?.into_iter().map(|index| module.functions()[index].code.start);
        Watch::Code(starts.collect())
    } else if let Some(offset) = target.offset {
        Watch::Code(vec![instruction(module, offset)?])
    } else if let Some((file, line)) = &target.line {
        Watch::Code(line_start(module, symbols.as_ref().ok_or_else(no_symbols)?, file, *line)?)
    } else {
        let program = &timeline.seek(tick, &cancel)?.program;
        let positions = frames(program);
        let none = || CliError::Question(format!("this does not exist at tick {tick}"));
        if let Some((frame, path)) = &target.variable {
            let symbols = symbols.as_ref().ok_or_else(no_symbols)?;
            let calls = calls(module, Some(symbols), &positions);
            let call = calls.get(*frame as usize).ok_or_else(none)?;
            let scene = Scene::new(program, call.position);
            let address = scene.address().unwrap_or_default();
            let found = symbols.follow(path, address, call.frame.as_ref(), &scene);
            let found = found.map_err(|error| CliError::Question(error.to_string()))?;
            eprintln!("{}", describe(&found));
            if found.doubt == Some(Doubt::Reused) {
                return Err(CliError::Question(format!(
                    "it is not certain where {path} is at tick {tick}. Ask at a tick closer to its last use"
                )));
            }
            if let (true, Some(Place::Memory { address, length })) = (found.shared, found.place) {
                return Err(CliError::Question(format!(
                    "{path} shares its bytes with other fields. Every write to one of them is found with \
                     --memory {address:#x}:{length}"
                )));
            }
            let place = found.place.and_then(|place| scene.watch(place, call.index as u32));
            let place = place.ok_or_else(|| {
                CliError::Question(format!("{path} is not stored in one place at tick {tick}"))
            })?;
            variable = Some((path, call.index as u32, found));
            place
        } else if let Some((frame, index)) = target.local {
            let calls = calls(module, symbols.as_ref(), &positions);
            let call = calls.get(frame as usize).ok_or_else(none)?;
            if usize::from(index) >= call.position.locals.len() {
                return Err(none());
            }
            let parameter = index < call.position.parameters;
            Watch::Local { frame: call.index as u32, index, parameter }
        } else {
            let depth = positions.len().checked_sub(1).filter(|depth| *depth > 0).ok_or_else(none)?;
            Watch::Depth(depth as u32)
        }
    };
    let answer = match options.after {
        // A place is a state, and the state at `tick` itself is not after it.
        // A write is an instruction, and the next one is executed at `tick`.
        Some(tick) if matches!(watch, Watch::Code(_) | Watch::Depth(_)) => {
            if tick >= recording.end() {
                return Err(CliError::Question("nothing comes after the end of the recording".to_owned()));
            }
            timeline.first(&watch, tick + 1, &cancel)?
        }
        Some(tick) => timeline.first(&watch, tick, &cancel)?,
        None => timeline.last(&watch, tick, &cancel)?,
    };
    eprintln!("{} segments replayed, {} skipped", answer.replayed.len(), answer.skipped);
    let found = answer.tick.ok_or_else(none)?;
    if let Some((path, frame, variable)) = variable {
        belongs(
            &mut timeline,
            symbols.as_ref(),
            path,
            frame,
            &variable,
            (tick, found, options.after.is_some()),
            &cancel,
        )?;
    }
    show(&mut timeline, symbols.as_ref(), found)
}

/// Refuses a write to the place of a variable while the place belonged to
/// something else. `after` tells the direction of the search.
fn belongs(
    timeline: &mut Timeline<'_>,
    symbols: Option<&Symbols>,
    path: &str,
    frame: u32,
    variable: &Variable,
    (tick, found, after): (u64, u64, bool),
    cancel: &Cancel,
) -> Result<(), CliError> {
    let valid = variable.valid.as_ref();
    let problem = match variable.owner {
        Owner::Program => None,
        // The state in which the write is executed still belongs to the variable.
        _ if after => {
            // With optimisation the next variable can begin with this write. The
            // place must be certain again after it.
            let left = timeline.is_left(frame, valid, tick..found + 1, cancel)?
                || (variable.listed
                    && place_of(timeline, symbols, path, frame, found + 1, cancel)? != variable.place);
            left.then(|| format!("nothing writes {path} after this tick as long as it is in this place"))
        }
        // The value comes from before the call.
        Owner::Caller => None,
        Owner::Call => {
            // A variable with a value has it from the last write, also if that
            // was before its block. One without a value shows the bytes of
            // another one.
            let valid = valid.filter(|_| variable.doubt == Some(Doubt::Unset));
            timeline
                .is_left(frame, valid, found + 1..tick, cancel)?
                .then(|| format!("this call of the function does not write {path} before this tick"))
        }
    };
    match problem {
        Some(problem) => {
            Err(CliError::Question(format!("{problem}. Something else uses the same place at tick {found}")))
        }
        None => Ok(()),
    }
}

/// The place of a variable at a tick, if the function still has it for
/// certain.
fn place_of(
    timeline: &mut Timeline<'_>,
    symbols: Option<&Symbols>,
    path: &str,
    frame: u32,
    tick: u64,
    cancel: &Cancel,
) -> Result<Option<Place>, CliError> {
    let program = &timeline.seek(tick, cancel)?.program;
    let positions = frames(program);
    let calls = calls(program.module(), symbols, &positions);
    let mut calls = calls.iter().filter(|call| call.index == frame as usize);
    Ok(calls.find_map(|call| {
        let scene = Scene::new(program, call.position);
        let found = symbols?.follow(path, scene.address()?, call.frame.as_ref(), &scene);
        found.ok().filter(|found| found.doubt != Some(Doubt::Reused))?.place
    }))
}

/// Shows where the program is at a tick.
fn show(timeline: &mut Timeline<'_>, symbols: Option<&Symbols>, tick: u64) -> Result<(), CliError> {
    let module = timeline.recording().module();
    let positions = frames(&timeline.seek(tick, &Cancel::default())?.program);
    let innermost = positions.last().into_iter();
    let calls = innermost.flat_map(|position| calls(module, symbols, std::slice::from_ref(position)));
    let mut text = format!("tick {tick}\n");
    for call in calls {
        text.push_str(&format!("{}\n", call.describe(module, symbols)));
    }
    print(&text)
}

/// The first instructions of a source line.
fn line_start(module: &Module, symbols: &Symbols, file: &str, line: u32) -> Result<Vec<u32>, CliError> {
    let wanted: Vec<_> = file.split(['/', '\\']).collect();
    let matches = |path: &str| path.split('/').collect::<Vec<_>>().ends_with(&wanted);
    let files = symbols.files().iter().enumerate().filter(|(_, path)| matches(path));
    let mut files: Vec<_> = files.map(|(number, path)| (number as u32, path)).collect();
    // The complete path of a file can be the end of another one.
    if let Some(exact) = files.iter().find(|(_, path)| path.split('/').eq(wanted.iter().copied())).copied() {
        files = vec![exact];
    }
    let number = match files[..] {
        [(number, _)] => number,
        [] => return Err(CliError::Question(format!("no source file of the program is called {file}"))),
        _ => {
            let shown: Vec<_> =
                files.iter().take(8).map(|(_, path)| format!("\n  {}", printable(path))).collect();
            let count = files.len();
            return Err(CliError::Question(format!(
                "{count} source files are called {file}:{}",
                shown.concat()
            )));
        }
    };
    let code = instructions(module, &symbols.line_code(number, line));
    if code.is_empty() {
        let near: Vec<_> = symbols.near_lines(number, line).iter().flatten().map(u32::to_string).collect();
        let near = if near.is_empty() {
            "The file has no code".to_owned()
        } else {
            format!("The nearest lines with code: {}", near.join(" and "))
        };
        return Err(CliError::Question(format!("line {line} of {file} has no code. {near}")));
    }
    Ok(code)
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
/// than one can have the same name.
fn functions(module: &Module, wanted: &str) -> Result<Vec<usize>, CliError> {
    let imported = module.imported_funcs();
    let count = module.functions().len();
    if let Ok(number) = wanted.parse::<u32>() {
        let defined = number.checked_sub(imported).map(|defined| defined as usize);
        return defined
            .filter(|defined| *defined < count)
            .map(|defined| vec![defined])
            .ok_or_else(|| CliError::Question(format!("function {number} has no code in the module")));
    }
    let names =
        || (0..count).filter_map(|index| Some((index, module.function_name(imported + index as u32)?)));
    let equal: Vec<_> = names().filter(|(_, name)| *name == wanted).map(|(index, _)| index).collect();
    if !equal.is_empty() {
        return Ok(equal);
    }
    let matching: Vec<_> = names().filter(|(_, name)| name.contains(wanted)).collect();
    match matching[..] {
        [(index, _)] => Ok(vec![index]),
        [] => Err(CliError::Question(format!("no function has {wanted} in its name"))),
        _ => {
            let shown: Vec<_> = matching
                .iter()
                .take(8)
                .map(|(index, name)| format!("\n  {} {}", imported + *index as u32, printable(name)))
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
