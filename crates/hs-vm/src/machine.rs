//! The interpreter. It is the reference for the meaning of every instruction.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::Trap;
use crate::instr::Op;
use crate::memory::Memory;
use crate::num::{self, Float, Slot};
use crate::ops::with_ops;
use crate::probe::{Probe, Step};
use crate::store::{Code, Store, Table};

/// Slots that one frame can address. The stack has this many slots behind its
/// limit, so that every slot number is valid without a check.
const WINDOW: usize = 1 << 16;
/// Return position of the outermost function.
pub(crate) const OUTSIDE: u32 = u32::MAX;

/// A called function. The first slot of the frame is `base`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    /// Where the caller continues
    pub return_pc: u32,
    /// The frame of the caller
    pub return_base: u32,
    /// The instance of the caller
    pub return_instance: u32,
}

/// A call of a function outside the machine. The caller of the machine reads
/// the arguments, does the work and calls [`Machine::finish_host_call`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostCall {
    /// The number given to [`Store::add_host_func`]
    pub id: u32,
    /// Address of the function
    pub func: u32,
    /// Instance that made the call
    pub instance: u32,
}

/// Why the machine returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    /// The requested tick is reached.
    Limit,
    /// The outermost function has returned.
    Finished,
    /// The program failed. The instruction did not take effect.
    Trapped(Trap),
    /// The next instruction calls a function outside the machine.
    Host(HostCall),
}

/// A function that cannot be started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CallError {
    /// There is no such function, or it is outside the machine.
    #[error("function {0} has no code")]
    NoCode(u32),
    /// The arguments or results do not fit the type of the function.
    #[error("the values do not fit the type of function {0}")]
    Values(u32),
    /// The machine does not wait for the results of a host call.
    #[error("no host call is pending")]
    NotWaiting,
}

/// The complete state of a running program.
#[derive(Debug, Clone)]
pub struct Machine {
    /// The instances
    pub store: Store,
    pub(crate) stack: Vec<u64>,
    pub(crate) frames: Vec<Frame>,
    pub(crate) pc: u32,
    pub(crate) base: u32,
    pub(crate) instance: u32,
    pub(crate) tick: u64,
    /// The function that was called from outside
    pub(crate) outermost: Option<u32>,
    pub(crate) exit: Option<Exit>,
}

type Window = [u64; WINDOW];

/// The slots of the frame at `base`.
#[inline(always)]
fn window(stack: &mut [u64], base: usize) -> &mut Window {
    // `Enter` keeps `base` within the limit, and the stack is longer by one
    // window.
    #[allow(clippy::expect_used, reason = "the length is checked by `Enter`")]
    stack[base..].first_chunk_mut().expect("the stack has a window behind its limit")
}

impl Machine {
    /// A machine that has not started a function.
    #[must_use]
    pub fn new(store: Store) -> Self {
        let slots = store.limits.stack_slots as usize + WINDOW;
        Self {
            store,
            stack: vec![0; slots],
            frames: Vec::new(),
            pc: 0,
            base: 0,
            instance: 0,
            tick: 0,
            outermost: None,
            exit: Some(Exit::Finished),
        }
    }

    /// Number of instructions executed so far.
    #[must_use]
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Position of the next instruction in the code of [`Self::instance`].
    #[must_use]
    pub fn pc(&self) -> u32 {
        self.pc
    }

    /// The running instance.
    #[must_use]
    pub fn instance(&self) -> u32 {
        self.instance
    }

    /// Number of functions that are being executed.
    #[must_use]
    pub fn depth(&self) -> usize {
        self.frames.len()
    }

    /// The functions that are being executed, outermost first.
    #[must_use]
    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }

    /// First slot of the running function.
    #[must_use]
    pub fn base(&self) -> u32 {
        self.base
    }

    /// The value of a slot, counted from the start of the stack.
    #[must_use]
    pub fn stack_slot(&self, slot: u32) -> Option<u64> {
        self.stack.get(slot as usize).copied()
    }

    /// Prepares the call of a function. Anything that was running is given up;
    /// the clock continues.
    ///
    /// # Errors
    ///
    /// Returns [`CallError`] if the function has no code or takes other
    /// arguments.
    pub fn call(&mut self, func: u32, arguments: &[u64]) -> Result<(), CallError> {
        let ty = self.store.func_type(func).ok_or(CallError::NoCode(func))?;
        let arguments = self.store.admit_all(&ty.params, arguments).ok_or(CallError::Values(func))?;
        let Code::Defined { instance, function } = self.store.funcs[func as usize].code else {
            return Err(CallError::NoCode(func));
        };
        let module = &self.store.instances[instance as usize].module;
        self.pc = module.functions[function as usize].code.start;
        self.base = 0;
        self.instance = instance;
        self.stack[..arguments.len()].copy_from_slice(&arguments);
        self.frames.clear();
        self.frames.push(Frame { return_pc: OUTSIDE, return_base: 0, return_instance: instance });
        self.outermost = Some(func);
        self.exit = None;
        Ok(())
    }

    /// The first `count` results of the function that has finished.
    #[must_use]
    pub fn results(&self, count: usize) -> &[u64] {
        &self.stack[..count]
    }

    /// The first `count` arguments of the pending host call.
    #[must_use]
    pub fn host_arguments(&self, count: usize) -> &[u64] {
        let start = self.host_slot();
        &self.stack[start..start + count]
    }

    fn host_slot(&self) -> usize {
        let module = &self.store.instances[self.instance as usize].module;
        self.base as usize + usize::from(module.code[self.pc as usize].d)
    }

    /// Completes the pending host call.
    ///
    /// # Errors
    ///
    /// Returns [`CallError`] if no call is pending or the results do not fit
    /// the type of the function. The call stays pending then.
    pub fn finish_host_call(&mut self, results: &[u64]) -> Result<(), CallError> {
        let Some(Exit::Host(HostCall { func, .. })) = self.exit else {
            return Err(CallError::NotWaiting);
        };
        let ty = self.store.func_type(func).ok_or(CallError::NoCode(func))?;
        let results = self.store.admit_all(&ty.results, results).ok_or(CallError::Values(func))?;
        let start = self.host_slot();
        self.stack[start..start + results.len()].copy_from_slice(&results);
        self.pc += 1;
        self.tick += 1;
        self.exit = None;
        Ok(())
    }

    /// Runs until the clock shows `limit` or something else ends the run. A
    /// limit that is already reached executes nothing.
    ///
    /// After [`Exit::Limit`] the run can continue. After any other exit the
    /// same exit is returned again, until the reason is removed.
    pub fn run(&mut self, limit: u64) -> Exit {
        self.run_probed(limit, &mut ())
    }

    /// The same as [`Self::run`], and shows every instruction to a probe
    /// before it is executed. If the probe stops the machine, the result is
    /// [`Exit::Limit`].
    ///
    /// A call of a function outside the machine is shown once, before
    /// [`Exit::Host`].
    pub fn run_probed<P: Probe>(&mut self, limit: u64, probe: &mut P) -> Exit {
        if let Some(exit) = self.exit {
            return exit;
        }
        // The loop only looks for the exact tick.
        if self.tick >= limit {
            return Exit::Limit;
        }
        let exit = self.interpret(limit, probe);
        if exit != Exit::Limit {
            self.exit = Some(exit);
        }
        exit
    }

    #[allow(clippy::too_many_lines, reason = "one arm for each instruction")]
    fn interpret<P: Probe>(&mut self, limit: u64, probe: &mut P) -> Exit {
        let Store { limits, free_pages, free_entries, funcs, tables, memories, globals, instances, .. } =
            &mut self.store;
        let stack = self.stack.as_mut_slice();
        let frames = &mut self.frames;
        let mut pc = self.pc as usize;
        let mut base = self.base as usize;
        let mut tick = self.tick;
        let mut current = self.instance;
        let mut no_memory = Memory::default();

        // One round for each change of the instance.
        let exit = 'run: loop {
            let instance = &mut instances[current as usize];
            let module = Arc::clone(&instance.module);
            let code = module.code.as_slice();
            let memory = match instance.memory {
                Some(address) => &mut memories[address as usize],
                None => &mut no_memory,
            };
            // Valid until the memory itself is used, see `with_memory`.
            let mut view = memory.view();
            let mut slots = window(stack, base);

            macro_rules! with_memory {
                ($result:expr) => {{
                    let result = $result;
                    view = memory.view();
                    result
                }};
            }
            macro_rules! attempt {
                ($result:expr) => {
                    match $result {
                        Ok(value) => value,
                        Err(trap) => break 'run Exit::Trapped(trap),
                    }
                };
            }
            // Leaves the function. The results are in its first slots.
            macro_rules! leave {
                () => {{
                    let frame = frames.pop().unwrap_or(Frame {
                        return_pc: OUTSIDE,
                        return_base: 0,
                        return_instance: current,
                    });
                    tick += 1;
                    if frame.return_pc == OUTSIDE {
                        break 'run Exit::Finished;
                    }
                    pc = frame.return_pc as usize;
                    base = frame.return_base as usize;
                    if frame.return_instance != current {
                        current = frame.return_instance;
                        continue 'run;
                    }
                    slots = window(stack, base);
                    continue;
                }};
            }
            // Calls a function by address, with arguments from slot `d` on.
            macro_rules! call {
                ($func:expr, $d:expr) => {{
                    let func: u32 = $func;
                    match funcs[func as usize].code {
                        Code::Host(id) => {
                            break 'run Exit::Host(HostCall { id, func, instance: current });
                        }
                        Code::Defined { instance: callee, function } => {
                            frames.push(Frame {
                                return_pc: pc as u32 + 1,
                                return_base: base as u32,
                                return_instance: current,
                            });
                            tick += 1;
                            base += usize::from($d);
                            if callee == current {
                                pc = module.functions[function as usize].code.start as usize;
                                slots = window(stack, base);
                                continue;
                            }
                            current = callee;
                            pc = instances[callee as usize].module.functions[function as usize].code.start
                                as usize;
                            continue 'run;
                        }
                    }
                }};
            }

            macro_rules! execute {
                (
                    cmp { $($c:ident $ci:ident $cb:ident $cbi:ident $cn:literal $ct:ident ($ca:ident, $cc:ident) => $ce:expr, not $not:ident $nb:ident $nbi:ident;)* }
                    int { $($i:ident $ii:ident $in:literal $it:ident ($ia:ident, $ib:ident) => $ie:expr;)* }
                    try_int { $($t:ident $ti:ident $tn:literal $tt:ident ($ta:ident, $tb:ident) => $te:expr;)* }
                    float { $($f:ident $fn:literal $ft:ident ($fa:ident, $fb:ident) => $fe:expr;)* }
                    unary { $($u:ident $un:literal $ut:ident ($ua:ident) => $ue:expr;)* }
                    try_unary { $($v:ident $vn:literal $vt:ident ($va:ident) => $ve:expr;)* }
                    load { $($l:ident $ln:literal $lw:literal ($lb:ident) => $le:expr;)* }
                    store { $($s:ident $sn:literal $sw:literal ($sv:ident) => $se:expr;)* }
                ) => {
                    loop {
                        if tick == limit {
                            break 'run Exit::Limit;
                        }
                        let i = code[pc];
                        if P::ACTIVE
                            && probe.step(&Step {
                                tick,
                                instance: current,
                                depth: frames.len(),
                                pc: pc as u32,
                                instr: i,
                                memory: instance.memory,
                                slots: &slots[..],
                                globals: &instance.globals,
                            })
                        {
                            break 'run Exit::Limit;
                        }
                        let (d, a, b) = (usize::from(i.d), usize::from(i.a), usize::from(i.b));
                        match i.op {
                            Op::Enter => {
                                if base + i.imm as usize > limits.stack_slots as usize
                                    || frames.len() > limits.call_depth as usize
                                {
                                    break 'run Exit::Trapped(Trap::StackExhausted);
                                }
                                slots[a..i.imm as usize].fill(0);
                            }
                            Op::Unreachable => break 'run Exit::Trapped(Trap::Unreachable),
                            Op::Copy => slots[d] = slots[a],
                            Op::CopyMany => slots.copy_within(a..a + b, d),
                            Op::Const32 => slots[d] = u64::from(i.imm),
                            Op::Const64 => slots[d] = i64::from(i.imm as i32) as u64,
                            Op::ConstPool => slots[d] = module.pool[i.imm as usize],
                            Op::Select => {
                                let condition = slots[usize::from(i.imm as u16)];
                                slots[d] = if condition as u32 != 0 { slots[a] } else { slots[b] };
                            }
                            Op::Br => {
                                pc = i.imm as usize;
                                tick += 1;
                                continue;
                            }
                            Op::BrIf => {
                                if slots[a] as u32 != 0 {
                                    pc = i.imm as usize;
                                    tick += 1;
                                    continue;
                                }
                            }
                            Op::BrIfNot => {
                                if slots[a] as u32 == 0 {
                                    pc = i.imm as usize;
                                    tick += 1;
                                    continue;
                                }
                            }
                            Op::BrTable => {
                                pc += 1 + (slots[a] as u32).min(i.imm) as usize;
                                tick += 1;
                                continue;
                            }
                            Op::Call => {
                                frames.push(Frame {
                                    return_pc: pc as u32 + 1,
                                    return_base: base as u32,
                                    return_instance: current,
                                });
                                pc = i.imm as usize;
                                base += d;
                                slots = window(stack, base);
                                tick += 1;
                                continue;
                            }
                            Op::CallImport => call!(instance.funcs[i.imm as usize], i.d),
                            Op::CallIndirect => {
                                let table = &tables[instance.tables[b] as usize];
                                let entry = table.entries.get(slots[a] as u32 as usize);
                                let reference = attempt!(entry.copied().ok_or(Trap::UndefinedElement));
                                let func =
                                    attempt!(reference.checked_sub(1).ok_or(Trap::UninitializedElement));
                                // Only a state from a damaged file can refer to
                                // a function that does not exist.
                                let ty = funcs.get(func as usize).map(|func| func.ty);
                                if ty != Some(instance.types[i.imm as usize]) {
                                    break 'run Exit::Trapped(Trap::IndirectCallTypeMismatch);
                                }
                                call!(func as u32, i.d)
                            }
                            Op::Return => leave!(),
                            Op::ReturnOne => {
                                slots[0] = slots[a];
                                leave!()
                            }
                            Op::ReturnMany => {
                                slots.copy_within(a..a + b, 0);
                                leave!()
                            }
                            Op::GlobalGet => {
                                slots[d] = globals[instance.globals[i.imm as usize] as usize].value;
                            }
                            Op::GlobalSet => {
                                globals[instance.globals[i.imm as usize] as usize].value = slots[a];
                            }
                            Op::RefFunc => slots[d] = u64::from(instance.funcs[i.imm as usize]) + 1,
                            Op::MemorySize => slots[d] = u64::from(with_memory!(memory.pages())),
                            Op::MemoryGrow => {
                                slots[d] = u64::from(with_memory!(memory.grow(slots[a] as u32, free_pages)).unwrap_or(u32::MAX));
                            }
                            Op::MemoryCopy => attempt!(with_memory!(memory.copy_within(
                                slots[d] as u32,
                                slots[a] as u32,
                                slots[b] as u32
                            ))),
                            Op::MemoryFill => attempt!(with_memory!(
                                memory
                                    .slice_mut(slots[d] as u32, slots[b] as u32)
                                    .map(|bytes| bytes.fill(slots[a] as u8))
                            )),
                            Op::MemoryInit => {
                                let segment = i.imm as usize;
                                let bytes: &[u8] = if instance.dropped_data[segment] {
                                    &[]
                                } else {
                                    &module.data[segment].bytes
                                };
                                let part = part(bytes, slots[a], slots[b]);
                                let part = attempt!(part.ok_or(Trap::MemoryOutOfBounds));
                                attempt!(with_memory!(memory.write(slots[d] as u32, part)));
                            }
                            Op::DataDrop => instance.dropped_data[i.imm as usize] = true,
                            Op::TableGet => {
                                let table = &tables[instance.tables[i.imm as usize] as usize];
                                let entry = table.entries.get(slots[a] as u32 as usize);
                                slots[d] = *attempt!(entry.ok_or(Trap::TableOutOfBounds));
                            }
                            Op::TableSet => {
                                let table = &mut tables[instance.tables[i.imm as usize] as usize];
                                let entry = table.entries.get_mut(slots[a] as u32 as usize);
                                *attempt!(entry.ok_or(Trap::TableOutOfBounds)) = slots[b];
                            }
                            Op::TableSize => {
                                let table = &tables[instance.tables[i.imm as usize] as usize];
                                slots[d] = table.entries.len() as u64;
                            }
                            Op::TableGrow => {
                                let table = &mut tables[instance.tables[i.imm as usize] as usize];
                                let grown = table.grow(slots[b] as u32, slots[a], free_entries);
                                slots[d] = u64::from(grown.unwrap_or(u32::MAX));
                            }
                            Op::TableFill => {
                                let table = &mut tables[instance.tables[i.imm as usize] as usize];
                                let entries = part_mut(&mut table.entries, slots[d], slots[b]);
                                attempt!(entries.ok_or(Trap::TableOutOfBounds)).fill(slots[a]);
                            }
                            Op::TableCopy => {
                                let (to, from) = halves(module.pool[i.imm as usize]);
                                let (to, from) = (instance.tables[to] as usize, instance.tables[from] as usize);
                                attempt!(copy_table(tables, (to, slots[d]), (from, slots[a]), slots[b]));
                            }
                            Op::TableInit => {
                                let (segment, table) = halves(module.pool[i.imm as usize]);
                                let items: &[u64] = if instance.dropped_elements[segment] {
                                    &[]
                                } else {
                                    &instance.elements[segment]
                                };
                                let items = part(items, slots[a], slots[b]);
                                let table = &mut tables[instance.tables[table] as usize];
                                let entries = part_mut(&mut table.entries, slots[d], slots[b]);
                                match (items, entries) {
                                    (Some(items), Some(entries)) => entries.copy_from_slice(items),
                                    _ => break 'run Exit::Trapped(Trap::TableOutOfBounds),
                                }
                            }
                            Op::ElemDrop => instance.dropped_elements[i.imm as usize] = true,
                            $(
                                Op::$c => {
                                    let ($ca, $cc) = ($ct::from_slot(slots[a]), $ct::from_slot(slots[b]));
                                    slots[d] = ($ce).to_slot();
                                }
                                Op::$ci => {
                                    let ($ca, $cc) = ($ct::from_slot(slots[a]), i.imm as i32 as $ct);
                                    slots[d] = ($ce).to_slot();
                                }
                                Op::$cb => {
                                    let ($ca, $cc) = ($ct::from_slot(slots[a]), $ct::from_slot(slots[b]));
                                    if $ce {
                                        pc = i.imm as usize;
                                        tick += 1;
                                        continue;
                                    }
                                }
                                Op::$cbi => {
                                    let ($ca, $cc) = ($ct::from_slot(slots[a]), i.b as i16 as $ct);
                                    if $ce {
                                        pc = i.imm as usize;
                                        tick += 1;
                                        continue;
                                    }
                                }
                            )*
                            $(
                                Op::$i => {
                                    let ($ia, $ib) = ($it::from_slot(slots[a]), $it::from_slot(slots[b]));
                                    slots[d] = ($ie).to_slot();
                                }
                                Op::$ii => {
                                    let ($ia, $ib) = ($it::from_slot(slots[a]), i.imm as i32 as $it);
                                    slots[d] = ($ie).to_slot();
                                }
                            )*
                            $(
                                Op::$t => {
                                    let ($ta, $tb) = ($tt::from_slot(slots[a]), $tt::from_slot(slots[b]));
                                    slots[d] = attempt!($te).to_slot();
                                }
                                Op::$ti => {
                                    let ($ta, $tb) = ($tt::from_slot(slots[a]), i.imm as i32 as $tt);
                                    slots[d] = attempt!($te).to_slot();
                                }
                            )*
                            $(Op::$f => {
                                let ($fa, $fb) = ($ft::from_slot(slots[a]), $ft::from_slot(slots[b]));
                                slots[d] = ($fe).to_slot();
                            })*
                            $(Op::$u => {
                                let $ua = $ut::from_slot(slots[a]);
                                slots[d] = ($ue).to_slot();
                            })*
                            $(Op::$v => {
                                let $va = $vt::from_slot(slots[a]);
                                slots[d] = attempt!($ve).to_slot();
                            })*
                            $(Op::$l => {
                                let address = u64::from(slots[a] as u32) + u64::from(i.imm);
                                let $lb = attempt!(view.load::<$lw>(address));
                                slots[d] = ($le).to_slot();
                            })*
                            $(Op::$s => {
                                let address = u64::from(slots[a] as u32) + u64::from(i.imm);
                                let $sv = slots[b];
                                attempt!(view.store::<$sw>(address, $se));
                            })*
                        }
                        pc += 1;
                        tick += 1;
                    }
                };
            }
            with_ops!(execute)
        };

        self.pc = pc as u32;
        self.base = base as u32;
        self.instance = current;
        self.tick = tick;
        exit
    }
}

/// `count` elements from `start` on. Both are the values of 32-bit slots.
fn part<T>(all: &[T], start: u64, count: u64) -> Option<&[T]> {
    let start = start as u32 as usize;
    all.get(start..start + count as u32 as usize)
}

fn part_mut<T>(all: &mut [T], start: u64, count: u64) -> Option<&mut [T]> {
    let start = start as u32 as usize;
    all.get_mut(start..start + count as u32 as usize)
}

/// The opposite of [`crate::lower::pair`].
fn halves(pair: u64) -> (usize, usize) {
    ((pair >> 32) as usize, pair as u32 as usize)
}

fn copy_table(tables: &mut [Table], to: (usize, u64), from: (usize, u64), count: u64) -> Result<(), Trap> {
    let outside = Trap::TableOutOfBounds;
    part(&tables[from.0].entries, from.1, count).ok_or(outside)?;
    part(&tables[to.0].entries, to.1, count).ok_or(outside)?;
    let (start, count) = (from.1 as u32 as usize, count as u32 as usize);
    let target = to.1 as u32 as usize;
    if to.0 == from.0 {
        tables[to.0].entries.copy_within(start..start + count, target);
    } else {
        let copied = tables[from.0].entries[start..start + count].to_vec();
        tables[to.0].entries[target..target + count].copy_from_slice(&copied);
    }
    Ok(())
}
