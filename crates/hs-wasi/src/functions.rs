//! The functions of WASI preview 1.

use std::fs;
use std::io::{Seek, SeekFrom};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime};

use hs_record::{Guest, LARGEST_WRITE, Reply};
use hs_vm::{FuncType, ValType};

use crate::Wasi;
use crate::errno::Errno;
use crate::files::{self, FileType, Item, Mode, SEEK, Stat, TELL, WRITE};
use crate::path::means_directory;

/// Most bytes that one call reads or writes. Programs must accept shorter
/// results, and the recorder keeps every read byte.
pub(crate) const LARGEST_TRANSFER: usize = 16 << 20;

/// Most buffers that one call fills. Each is a separate write in the recording,
/// which has a limit for them.
const MOST_BUFFERS: usize = 1 << 16;

/// A waiting program looks this often whether the recording is stopped.
const LONGEST_SLEEP: Duration = Duration::from_millis(50);

macro_rules! functions {
    ($($function:ident $name:literal $params:literal;)*) => {
        /// A known function.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum Function {
            $($function,)*
        }

        /// Name and parameters: `i` for 32 bits, `l` for 64 bits. All return
        /// an error number, only `proc_exit` does not return.
        const FUNCTIONS: &[(Function, &str, &str)] = &[$((Function::$function, $name, $params),)*];
    };
}

functions! {
    ArgsGet "args_get" "ii";
    ArgsSizesGet "args_sizes_get" "ii";
    EnvironGet "environ_get" "ii";
    EnvironSizesGet "environ_sizes_get" "ii";
    ClockResGet "clock_res_get" "ii";
    ClockTimeGet "clock_time_get" "ili";
    FdAdvise "fd_advise" "illi";
    FdAllocate "fd_allocate" "ill";
    FdClose "fd_close" "i";
    FdDatasync "fd_datasync" "i";
    FdFdstatGet "fd_fdstat_get" "ii";
    FdFdstatSetFlags "fd_fdstat_set_flags" "ii";
    FdFdstatSetRights "fd_fdstat_set_rights" "ill";
    FdFilestatGet "fd_filestat_get" "ii";
    FdFilestatSetSize "fd_filestat_set_size" "il";
    FdFilestatSetTimes "fd_filestat_set_times" "illi";
    FdPread "fd_pread" "iiili";
    FdPrestatGet "fd_prestat_get" "ii";
    FdPrestatDirName "fd_prestat_dir_name" "iii";
    FdPwrite "fd_pwrite" "iiili";
    FdRead "fd_read" "iiii";
    FdReaddir "fd_readdir" "iiili";
    FdRenumber "fd_renumber" "ii";
    FdSeek "fd_seek" "ilii";
    FdSync "fd_sync" "i";
    FdTell "fd_tell" "ii";
    FdWrite "fd_write" "iiii";
    PathCreateDirectory "path_create_directory" "iii";
    PathFilestatGet "path_filestat_get" "iiiii";
    PathFilestatSetTimes "path_filestat_set_times" "iiiilli";
    PathLink "path_link" "iiiiiii";
    PathOpen "path_open" "iiiiillii";
    PathReadlink "path_readlink" "iiiiii";
    PathRemoveDirectory "path_remove_directory" "iii";
    PathRename "path_rename" "iiiiii";
    PathSymlink "path_symlink" "iiiii";
    PathUnlinkFile "path_unlink_file" "iii";
    PollOneoff "poll_oneoff" "iiii";
    ProcExit "proc_exit" "i";
    ProcRaise "proc_raise" "i";
    RandomGet "random_get" "ii";
    SchedYield "sched_yield" "";
    SockAccept "sock_accept" "iii";
    SockRecv "sock_recv" "iiiiii";
    SockSend "sock_send" "iiiii";
    SockShutdown "sock_shutdown" "ii";
}

impl Function {
    /// The function with this name, if the program expects the right type.
    pub fn find(name: &str, ty: &FuncType) -> Option<Self> {
        let (function, _, params) = FUNCTIONS.iter().find(|(_, known, _)| *known == name)?;
        let params = params.chars().map(|param| if param == 'l' { ValType::I64 } else { ValType::I32 });
        let results: &[ValType] = if *function == Self::ProcExit { &[] } else { &[ValType::I32] };
        (ty.params.iter().copied().eq(params) && ty.results == results).then_some(*function)
    }
}

impl Wasi {
    pub(crate) fn execute(&mut self, function: Function, arguments: &[u64], guest: &mut Guest<'_>) -> Reply {
        if function == Function::ProcExit {
            return Reply::Exit(arguments[0] as u32);
        }
        let errno = match self.function(function, arguments, guest) {
            Ok(()) => 0,
            Err(errno) => errno.0,
        };
        Reply::Results(vec![errno.into()])
    }

    #[allow(clippy::too_many_lines, reason = "one arm for each function")]
    fn function(&mut self, function: Function, all: &[u64], guest: &mut Guest<'_>) -> Result<(), Errno> {
        // The number of arguments was checked with the type.
        let arg = |index: usize| all[index] as u32;
        let long = |index: usize| all[index];
        let path = |guest: &Guest<'_>, index: usize| {
            guest.read(arg(index), arg(index + 1)).map(<[u8]>::to_vec).map_err(Errno::from)
        };
        let files = &mut self.files;
        match function {
            Function::ArgsGet => list(guest, &self.arguments, arg(0), arg(1))?,
            Function::ArgsSizesGet => sizes(guest, &self.arguments, arg(0), arg(1))?,
            Function::EnvironGet => list(guest, &self.environment, arg(0), arg(1))?,
            Function::EnvironSizesGet => sizes(guest, &self.environment, arg(0), arg(1))?,
            Function::ClockResGet => {
                self.time(arg(0))?;
                guest.write(arg(1), &100_u64.to_le_bytes())?;
            }
            Function::ClockTimeGet => {
                let now = self.time(arg(0))?;
                guest.write(arg(2), &now.to_le_bytes())?;
            }

            Function::FdAdvise => {
                files.file(arg(0))?;
            }
            Function::FdAllocate => {
                let file = files.file(arg(0))?;
                let end = long(1).checked_add(long(2)).ok_or(Errno::INVAL)?;
                if file.metadata()?.len() < end {
                    file.set_len(end)?;
                }
            }
            Function::FdClose => files.close(arg(0))?,
            Function::FdDatasync | Function::FdSync => {
                let file = files.get(arg(0))?;
                let file_rights = file.rights;
                match &file.item {
                    // Windows refuses this for a file that is only read. There is
                    // nothing to write then.
                    Item::File(file) if file_rights & WRITE != 0 => file.sync_all()?,
                    Item::File(_) => {}
                    Item::Directory { .. } => {}
                    _ => return Err(Errno::INVAL),
                }
            }
            Function::FdFdstatGet => {
                let file = files.get(arg(0))?;
                // A terminal is recognised by the missing right to seek.
                let hidden = if file.ty == FileType::Terminal { SEEK | TELL } else { 0 };
                let mut stat = [0; 24];
                stat[0] = file.ty as u8;
                stat[2..4].copy_from_slice(&file.flags.to_le_bytes());
                stat[8..16].copy_from_slice(&(file.rights & !hidden).to_le_bytes());
                stat[16..].copy_from_slice(&file.inheriting.to_le_bytes());
                guest.write(arg(1), &stat)?;
            }
            Function::FdFdstatSetFlags => {
                files.get(arg(0))?.flags = arg(1) as u16;
            }
            Function::FdFdstatSetRights => {
                let file = files.get(arg(0))?;
                if long(1) & !file.rights != 0 || long(2) & !file.inheriting != 0 {
                    return Err(Errno::NOTCAPABLE);
                }
                (file.rights, file.inheriting) = (long(1), long(2));
            }
            Function::FdFilestatGet => write_stat(guest, arg(1), &files.stat(arg(0))?)?,
            Function::FdFilestatSetSize => files.file(arg(0))?.set_len(long(1))?,
            Function::FdFilestatSetTimes => {
                files::set_times(files.file(arg(0))?, long(1), long(2), arg(3) as u16)?;
            }
            Function::FdPread => self.read(guest, arg(0), arg(1), arg(2), Some(long(3)), arg(4))?,
            Function::FdRead => self.read(guest, arg(0), arg(1), arg(2), None, arg(3))?,
            Function::FdPwrite => self.write(guest, arg(0), arg(1), arg(2), Some(long(3)), arg(4))?,
            Function::FdWrite => self.write(guest, arg(0), arg(1), arg(2), None, arg(3))?,
            Function::FdPrestatGet => {
                let name = files.get(arg(0))?.name.as_ref().ok_or(Errno::BADF)?;
                let mut stat = [0; 8];
                stat[4..].copy_from_slice(&(name.len() as u32).to_le_bytes());
                guest.write(arg(1), &stat)?;
            }
            Function::FdPrestatDirName => {
                let name = files.get(arg(0))?.name.as_ref().ok_or(Errno::BADF)?;
                if name.len() > arg(2) as usize {
                    return Err(Errno(37));
                }
                guest.write(arg(1), name.as_bytes())?;
            }
            Function::FdReaddir => {
                let space = guest.read(arg(1), arg(2))?.len();
                let from = long(3);
                let mut bytes = Vec::new();
                let mut next = from;
                for (name, ty) in files.list(arg(0), from)? {
                    next += 1;
                    if bytes.len() >= space {
                        break;
                    }
                    bytes.extend(next.to_le_bytes());
                    // The number of the file is only known after a look at it.
                    bytes.extend(0_u64.to_le_bytes());
                    bytes.extend((name.len() as u32).to_le_bytes());
                    bytes.extend([*ty as u8, 0, 0, 0]);
                    bytes.extend(name.as_bytes());
                }
                // A cut last entry tells the program to use more space.
                bytes.truncate(space);
                guest.write(arg(1), &bytes)?;
                guest.write(arg(4), &(bytes.len() as u32).to_le_bytes())?;
            }
            Function::FdRenumber => files.renumber(arg(0), arg(1))?,
            Function::FdSeek => {
                let target = match arg(2) {
                    0 => SeekFrom::Start(long(1)),
                    1 => SeekFrom::Current(long(1) as i64),
                    2 => SeekFrom::End(long(1) as i64),
                    _ => return Err(Errno::INVAL),
                };
                let position = files.file(arg(0))?.seek(target)?;
                guest.write(arg(3), &position.to_le_bytes())?;
            }
            Function::FdTell => {
                let position = files.file(arg(0))?.stream_position()?;
                guest.write(arg(1), &position.to_le_bytes())?;
            }

            Function::PathCreateDirectory => {
                fs::create_dir(files.place(arg(0), &path(guest, 1)?)?.host())?;
            }
            Function::PathFilestatGet => {
                let place = files.place(arg(0), &path(guest, 2)?)?;
                let follow = arg(1) & 1 != 0;
                let found = if follow { place.metadata_without_link()? } else { place.metadata()? };
                write_stat(guest, arg(4), &Stat::new(files::number(&place.host()), &found))?;
            }
            Function::PathFilestatSetTimes => {
                let place = files.place(arg(0), &path(guest, 2)?)?;
                place.metadata_without_link()?;
                let file = files::open_for_times(&place.host())?;
                files::set_times(&file, long(4), long(5), arg(6) as u16)?;
            }
            Function::PathOpen => {
                let path = path(guest, 2)?;
                let place = files.place(arg(0), &path)?;
                // The result must have a place before a file is created.
                guest.read(arg(8), 4)?;
                let how = arg(4);
                let mode = Mode {
                    create: how & 1 != 0,
                    directory: how & 2 != 0,
                    exclusive: how & 4 != 0,
                    truncate: how & 8 != 0,
                    flags: arg(7) as u16,
                    rights: long(5),
                    inheriting: long(6),
                };
                // Only a file can be created here.
                if mode.create
                    && !mode.directory
                    && means_directory(&path)
                    && place.metadata().err() == Some(Errno::NOENT)
                {
                    return Err(Errno::ISDIR);
                }
                let number = files.open(place, mode)?;
                guest.write(arg(8), &number.to_le_bytes())?;
            }
            Function::PathReadlink => {
                let found = files.place(arg(0), &path(guest, 1)?)?.metadata()?;
                // Links are visible in listings, but their target is not.
                return Err(if found.is_symlink() { Errno::NOTCAPABLE } else { Errno::INVAL });
            }
            Function::PathRemoveDirectory => {
                let place = files.place(arg(0), &path(guest, 1)?)?;
                if !place.metadata()?.is_dir() {
                    return Err(Errno::NOTDIR);
                }
                if place.names.is_empty() {
                    return Err(Errno::NOTCAPABLE);
                }
                fs::remove_dir(place.host())?;
            }
            Function::PathRename => {
                let from = files.place(arg(0), &path(guest, 1)?)?;
                let target = path(guest, 4)?;
                let to = files.place(arg(3), &target)?;
                if means_directory(&target) && !from.metadata()?.is_dir() {
                    return Err(Errno::NOTDIR);
                }
                files.rename(&from, &to)?;
            }
            Function::PathUnlinkFile => {
                files::remove_file(&files.place(arg(0), &path(guest, 1)?)?)?;
            }

            Function::PollOneoff => self.poll(guest, arg(0), arg(1), arg(2), arg(3))?,
            Function::RandomGet => {
                let length = guest.read(arg(0), arg(1))?.len();
                // The result cannot be shorter, so only a call that no
                // recording can hold is refused.
                if length > LARGEST_WRITE {
                    return Err(Errno::INVAL);
                }
                let mut bytes = vec![0; length];
                getrandom::fill(&mut bytes).map_err(|_| Errno::IO)?;
                guest.write(arg(0), &bytes)?;
            }
            Function::SchedYield => std::thread::yield_now(),
            Function::PathLink
            | Function::PathSymlink
            | Function::ProcExit
            | Function::ProcRaise
            | Function::SockAccept
            | Function::SockRecv
            | Function::SockSend
            | Function::SockShutdown => return Err(Errno::NOTSUP),
        }
        Ok(())
    }

    /// The time of a clock in nanoseconds.
    fn time(&self, clock: u32) -> Result<u64, Errno> {
        match clock {
            0 => Ok(files::nanoseconds(SystemTime::now())),
            // The time of the process is not measured separately.
            1..=3 => Ok(self.started.elapsed().as_nanos() as u64),
            _ => Err(Errno::INVAL),
        }
    }

    fn read(
        &mut self,
        guest: &mut Guest<'_>,
        file: u32,
        buffers: u32,
        count: u32,
        at: Option<u64>,
        result: u32,
    ) -> Result<(), Errno> {
        guest.read(result, 4)?;
        let mut buffers = ranges(guest, buffers, count)?;
        buffers.truncate(MOST_BUFFERS);
        let length = buffers.iter().map(|(_, length)| *length as usize).sum::<usize>().min(LARGEST_TRANSFER);
        let bytes = self.files.read(file, length, at)?;
        let mut rest = bytes.as_slice();
        for (address, length) in buffers {
            let (part, next) = rest.split_at(rest.len().min(length as usize));
            guest.write(address, part)?;
            rest = next;
        }
        guest.write(result, &(bytes.len() as u32).to_le_bytes())?;
        Ok(())
    }

    fn write(
        &mut self,
        guest: &mut Guest<'_>,
        file: u32,
        buffers: u32,
        count: u32,
        at: Option<u64>,
        result: u32,
    ) -> Result<(), Errno> {
        guest.read(result, 4)?;
        let mut bytes = Vec::new();
        for (address, length) in ranges(guest, buffers, count)? {
            let space = LARGEST_TRANSFER - bytes.len();
            bytes.extend(guest.read(address, length.min(space as u32))?);
        }
        self.files.write(file, &bytes, at)?;
        guest.write(result, &(bytes.len() as u32).to_le_bytes())?;
        Ok(())
    }

    /// Waits, and ends with an error if the recording is stopped.
    fn wait(&self, time: Duration) -> Result<(), Errno> {
        let start = Instant::now();
        loop {
            if self.stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
                return Err(Errno::INTR);
            }
            let left = time.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Ok(());
            }
            std::thread::sleep(left.min(LONGEST_SLEEP));
        }
    }

    /// Waits for the first of several times. Files are always ready.
    fn poll(
        &mut self,
        guest: &mut Guest<'_>,
        subscriptions: u32,
        events: u32,
        count: u32,
        result: u32,
    ) -> Result<(), Errno> {
        guest.read(result, 4)?;
        if count == 0 {
            return Err(Errno::INVAL);
        }
        let asked = guest.read(subscriptions, count.checked_mul(48).ok_or(Errno::INVAL)?)?;
        guest.read(events, count * 32)?;
        let mut ready: Vec<([u8; 8], u8, u16)> = Vec::new();
        let mut clocks = Vec::new();
        for one in asked.as_chunks::<48>().0 {
            let number = |at: usize| u64::from_le_bytes(std::array::from_fn(|byte| one[at + byte]));
            let user = std::array::from_fn(|byte| one[byte]);
            match one[8] {
                0 => {
                    let now = self.time(number(16) as u32)?;
                    let absolute = number(40) & 1 != 0;
                    let left = if absolute { number(24).saturating_sub(now) } else { number(24) };
                    clocks.push((user, left));
                }
                ty @ 1..=2 => {
                    let error = self.files.get(number(16) as u32).err().map_or(0, |errno| errno.0);
                    ready.push((user, ty, error));
                }
                _ => return Err(Errno::INVAL),
            }
        }
        let wait = if ready.is_empty() { clocks.iter().map(|clock| clock.1).min().unwrap_or(0) } else { 0 };
        self.wait(Duration::from_nanos(wait))?;
        ready.extend(clocks.into_iter().filter(|(_, left)| *left <= wait).map(|(user, _)| (user, 0, 0)));
        // The program asks again for the others.
        ready.truncate(MOST_BUFFERS);
        for (address, (user, ty, error)) in (events..).step_by(32).zip(&ready) {
            let mut event = [0; 32];
            event[..8].copy_from_slice(user);
            event[8..10].copy_from_slice(&error.to_le_bytes());
            event[10] = *ty;
            guest.write(address, &event)?;
        }
        guest.write(result, &(ready.len() as u32).to_le_bytes())?;
        Ok(())
    }
}

/// Writes texts one after the other, and a table with their addresses.
fn list(guest: &mut Guest<'_>, texts: &[Vec<u8>], table: u32, buffer: u32) -> Result<(), Errno> {
    let mut addresses = Vec::new();
    let mut next = buffer;
    for text in texts {
        addresses.extend(next.to_le_bytes());
        next = next.checked_add(text.len() as u32).ok_or(Errno::FAULT)?;
    }
    guest.write(table, &addresses)?;
    guest.write(buffer, &texts.concat())?;
    Ok(())
}

fn sizes(guest: &mut Guest<'_>, texts: &[Vec<u8>], count: u32, size: u32) -> Result<(), Errno> {
    guest.write(count, &(texts.len() as u32).to_le_bytes())?;
    guest.write(size, &(texts.iter().map(Vec::len).sum::<usize>() as u32).to_le_bytes())?;
    Ok(())
}

/// Reads a list of buffers. All of them must be inside the memory. Empty ones
/// are left out.
fn ranges(guest: &Guest<'_>, list: u32, count: u32) -> Result<Vec<(u32, u32)>, Errno> {
    let list = guest.read(list, count.checked_mul(8).ok_or(Errno::INVAL)?)?;
    let pairs = list.as_chunks::<8>().0.iter().map(|pair| {
        let [a, b, c, d, e, f, g, h] = *pair;
        (u32::from_le_bytes([a, b, c, d]), u32::from_le_bytes([e, f, g, h]))
    });
    let mut all = Vec::new();
    for (address, length) in pairs {
        guest.read(address, length)?;
        if length > 0 {
            all.push((address, length));
        }
    }
    Ok(all)
}

fn write_stat(guest: &mut Guest<'_>, address: u32, stat: &Stat) -> Result<(), Errno> {
    let mut bytes = [0; 64];
    let numbers = [
        (0, 1),
        (8, stat.id),
        (24, 1),
        (32, stat.size),
        (40, stat.accessed),
        (48, stat.modified),
        (56, stat.modified),
    ];
    for (at, number) in numbers {
        bytes[at..at + 8].copy_from_slice(&u64::to_le_bytes(number));
    }
    bytes[16] = stat.ty as u8;
    guest.write(address, &bytes)?;
    Ok(())
}
