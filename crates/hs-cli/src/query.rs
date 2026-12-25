//! `hindsight state`, `hindsight memory` and `hindsight find`

use std::io::{self, Write};
use std::path::PathBuf;

use clap::Args;
use hs_query::{Cancel, Position, Timeline, Watch, frames};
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
    /// Also show parameters and locals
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

pub(crate) fn state(options: &State) -> Result<(), CliError> {
    let recording = open(&options.recording)?;
    let mut timeline = Timeline::new(&recording);
    let replay = timeline.seek(options.at.unwrap_or(recording.end()), &Cancel::default())?;
    let mut text = format!("tick {} of {}\n", replay.tick(), recording.end());
    let module = recording.module();
    for (number, position) in frames(&replay.program).iter().rev().enumerate() {
        text.push_str(&format!("#{number:<3} {}\n", place(module, position)));
        if options.locals {
            for (index, value) in values(module, position).iter().enumerate() {
                let kind = if index < usize::from(position.parameters) { "parameter" } else { "local" };
                text.push_str(&format!("       {kind} {index} = {value}\n"));
            }
        }
    }
    print(&text)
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
    let cancel = Cancel::default();
    let mut timeline = Timeline::new(&recording);
    let tick = options.after.or(options.before).unwrap_or(recording.end());

    let target = &options.target;
    let watch = if let Some((start, length)) = target.memory {
        Watch::Memory { memory: 0, start, length }
    } else if let Some(index) = target.global {
        Watch::Global(index)
    } else if let Some(name) = &target.function {
        let starts = functions(module, name)?.into_iter().map(|index| module.functions()[index].code.start);
        Watch::Code(starts.collect())
    } else if let Some(offset) = target.offset {
        Watch::Code(vec![instruction(module, offset)?])
    } else {
        let places = frames(&timeline.seek(tick, &cancel)?.program);
        let none = || CliError::Question(format!("this does not exist at tick {tick}"));
        if let Some((frame, index)) = target.local {
            let frame = places.len().checked_sub(frame as usize + 1).ok_or_else(none)?;
            if usize::from(index) >= places[frame].locals.len() {
                return Err(none());
            }
            let parameter = index < places[frame].parameters;
            Watch::Local { frame: frame as u32, index, parameter }
        } else {
            let depth = places.len().checked_sub(1).filter(|depth| *depth > 0).ok_or_else(none)?;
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
    eprintln!("{} segments replayed, {} skipped", answer.scanned, answer.skipped);
    let Some(tick) = answer.tick else {
        return Err(CliError::Question("nothing was found".to_owned()));
    };
    let places = frames(&timeline.seek(tick, &cancel)?.program);
    let place = places.last().map(|position| place(module, position)).unwrap_or_default();
    print(&format!("tick {tick}\n{place}\n"))
}

fn print(text: &str) -> Result<(), CliError> {
    io::stdout().lock().write_all(text.as_bytes()).map_err(CliError::Output)
}

fn name(module: &Module, function: u32) -> String {
    module.function_name(function).map_or_else(|| format!("function {function}"), printable)
}

/// The name of a function, the offset of its instruction and the instruction.
fn place(module: &Module, position: &Position) -> String {
    let instruction = module.code().get(position.pc as usize).map(ToString::to_string).unwrap_or_default();
    let offset = module.offset(position.pc).unwrap_or_default();
    format!("{}  {offset:#x}  {instruction}", name(module, position.function))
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
