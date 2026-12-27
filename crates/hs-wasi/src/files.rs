//! Open files of the program.

use std::fs::{File, FileTimes, Metadata, OpenOptions};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::WasiError;
use crate::errno::Errno;
use crate::path::{Directory, Place};

pub(crate) const READ: u64 = 1 << 1;
pub(crate) const SEEK: u64 = 1 << 2;
pub(crate) const TELL: u64 = 1 << 5;
pub(crate) const WRITE: u64 = 1 << 6;
/// All rights of preview 1 except those for sockets.
const ALL: u64 = (1 << 28) - 1;

pub(crate) const APPEND: u16 = 1;

/// Files that can be open at the same time.
const MOST: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileType {
    Unknown = 0,
    Terminal = 2,
    Directory = 3,
    Regular = 4,
    Link = 7,
}

pub(crate) enum Item {
    Input(Box<dyn Read>),
    Output(Box<dyn Write>),
    File(File),
    Directory {
        place: Place,
        /// Name and type of each entry, read when a listing starts
        listing: Vec<(String, FileType)>,
    },
}

pub(crate) struct OpenFile {
    pub item: Item,
    pub ty: FileType,
    /// The inode number. It is made from the path, because Windows has none.
    pub id: u64,
    pub flags: u16,
    pub rights: u64,
    pub inheriting: u64,
    /// The name for the program, if it was given at the start
    pub name: Option<String>,
}

pub(crate) struct Files {
    open: Vec<Option<OpenFile>>,
}

pub(crate) struct Stat {
    pub id: u64,
    pub ty: FileType,
    pub size: u64,
    pub accessed: u64,
    pub modified: u64,
}

/// How to open a file.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Mode {
    pub create: bool,
    pub directory: bool,
    pub exclusive: bool,
    pub truncate: bool,
    pub flags: u16,
    pub rights: u64,
    pub inheriting: u64,
}

impl Files {
    pub fn new(
        input: Box<dyn Read>,
        output: Box<dyn Write>,
        errors: Box<dyn Write>,
        terminals: [bool; 3],
        directories: Vec<Directory>,
    ) -> Result<Self, WasiError> {
        let mut open = Vec::new();
        let streams =
            [(Item::Input(input), READ), (Item::Output(output), WRITE), (Item::Output(errors), WRITE)];
        for ((item, rights), terminal) in streams.into_iter().zip(terminals) {
            open.push(Some(OpenFile {
                item,
                ty: if terminal { FileType::Terminal } else { FileType::Unknown },
                id: open.len() as u64,
                flags: 0,
                rights,
                inheriting: 0,
                name: None,
            }));
        }
        for directory in directories {
            let path = directory.host.display().to_string();
            let failed = |source| WasiError::Directory { path: path.clone(), source };
            let root = directory.host.canonicalize().map_err(failed)?;
            if !root.is_dir() {
                return Err(failed(io::Error::from(io::ErrorKind::NotADirectory)));
            }
            open.push(Some(OpenFile {
                id: number(&root),
                item: Item::Directory { place: Place { root, names: Vec::new() }, listing: Vec::new() },
                ty: FileType::Directory,
                flags: 0,
                rights: ALL,
                inheriting: ALL,
                name: Some(directory.guest),
            }));
        }
        Ok(Self { open })
    }

    pub fn get(&mut self, number: u32) -> Result<&mut OpenFile, Errno> {
        self.open.get_mut(number as usize).and_then(Option::as_mut).ok_or(Errno::BADF)
    }

    /// A file on the disk, not a stream or directory.
    pub fn file(&mut self, number: u32) -> Result<&mut File, Errno> {
        match &mut self.get(number)?.item {
            Item::File(file) => Ok(file),
            Item::Directory { .. } => Err(Errno::ISDIR),
            Item::Input(_) | Item::Output(_) => Err(Errno::SPIPE),
        }
    }

    /// The place that a path means, seen from an open directory.
    pub fn place(&mut self, number: u32, path: &[u8]) -> Result<Place, Errno> {
        match &self.get(number)?.item {
            Item::Directory { place, .. } => place.join(path),
            _ => Err(Errno::NOTDIR),
        }
    }

    pub fn close(&mut self, number: u32) -> Result<(), Errno> {
        self.get(number)?;
        self.open[number as usize] = None;
        Ok(())
    }

    pub fn renumber(&mut self, from: u32, to: u32) -> Result<(), Errno> {
        self.get(from)?;
        self.get(to)?;
        if from != to {
            self.open[to as usize] = self.open[from as usize].take();
        }
        Ok(())
    }

    fn add(&mut self, file: OpenFile) -> Result<u32, Errno> {
        let free = self.open.iter().position(Option::is_none).unwrap_or(self.open.len());
        if free >= MOST {
            // Too many open files
            return Err(Errno(33));
        }
        if free == self.open.len() {
            self.open.push(None);
        }
        self.open[free] = Some(file);
        Ok(free as u32)
    }

    pub fn open(&mut self, place: Place, mode: Mode) -> Result<u32, Errno> {
        let path = place.host();
        let found = match place.metadata() {
            Ok(found) if found.is_symlink() => return Err(Errno::LOOP),
            Ok(_) if mode.create && mode.exclusive => return Err(Errno::EXIST),
            Ok(found) => Some(found),
            Err(Errno::NOENT) if mode.create && !mode.directory => None,
            Err(error) => return Err(error),
        };
        let id = number(&path);
        let (rights, inheriting) = (mode.rights, mode.inheriting);
        if found.as_ref().is_some_and(Metadata::is_dir) {
            if mode.create || mode.truncate || (rights & WRITE != 0 && !mode.directory) {
                return Err(Errno::ISDIR);
            }
            let item = Item::Directory { place, listing: Vec::new() };
            let ty = FileType::Directory;
            return self.add(OpenFile { item, ty, id, flags: mode.flags, rights, inheriting, name: None });
        }
        if mode.directory {
            return Err(Errno::NOTDIR);
        }
        let write = rights & WRITE != 0 || mode.truncate;
        let file = OpenOptions::new()
            .read(rights & READ != 0 || !write)
            .write(write)
            // Creating needs the right to write on this side, even if the
            // program only wants to read the new file.
            .create(mode.create && write)
            .truncate(mode.truncate)
            .open(&path);
        let file = match file {
            Err(error) if error.kind() == io::ErrorKind::NotFound && mode.create => {
                File::create_new(&path)?;
                File::open(&path)?
            }
            other => other?,
        };
        let ty = FileType::Regular;
        let item = Item::File(file);
        self.add(OpenFile { item, ty, id, flags: mode.flags, rights, inheriting, name: None })
    }

    /// Reads at most `length` bytes, at a position or at the current one.
    pub fn read(&mut self, number: u32, length: usize, at: Option<u64>) -> Result<Vec<u8>, Errno> {
        let file = self.get(number)?;
        if file.rights & READ == 0 {
            return Err(Errno::BADF);
        }
        let mut bytes = vec![0; length];
        let count = match &mut file.item {
            Item::Input(input) if at.is_none() => retry(|| input.read(&mut bytes))?,
            Item::File(file) => at_position(file, at, |file| retry(|| file.read(&mut bytes)))?,
            Item::Directory { .. } => return Err(Errno::ISDIR),
            Item::Input(_) | Item::Output(_) => return Err(Errno::SPIPE),
        };
        bytes.truncate(count);
        Ok(bytes)
    }

    /// Writes all bytes, at a position or at the current one.
    pub fn write(&mut self, number: u32, bytes: &[u8], at: Option<u64>) -> Result<(), Errno> {
        let file = self.get(number)?;
        if file.rights & WRITE == 0 {
            return Err(Errno::BADF);
        }
        // Only this program writes to the file, so going to the end first is
        // the same as appending. On Windows a file opened for appending could
        // not be cut.
        let append = file.flags & APPEND != 0 && at.is_none();
        match &mut file.item {
            Item::Output(output) if at.is_none() => {
                output.write_all(bytes)?;
                output.flush()?;
            }
            Item::File(file) => {
                if append {
                    file.seek(SeekFrom::End(0))?;
                }
                at_position(file, at, |file| file.write_all(bytes))?;
            }
            Item::Directory { .. } => return Err(Errno::ISDIR),
            Item::Input(_) | Item::Output(_) => return Err(Errno::SPIPE),
        }
        Ok(())
    }

    pub fn stat(&mut self, number: u32) -> Result<Stat, Errno> {
        let file = self.get(number)?;
        let (id, ty) = (file.id, file.ty);
        match &file.item {
            Item::File(file) => Ok(Stat::new(id, &file.metadata()?)),
            Item::Directory { place, .. } => {
                place.check()?;
                Ok(Stat::new(id, &place.metadata()?))
            }
            _ => Ok(Stat { id, ty, size: 0, accessed: 0, modified: 0 }),
        }
    }

    /// Renames a file or directory. Open directories keep their meaning.
    pub fn rename(&mut self, from: &Place, to: &Place) -> Result<(), Errno> {
        if from.names.is_empty() || to.names.is_empty() {
            return Err(Errno::NOTCAPABLE);
        }
        // A moved link could take the place of a directory that is open.
        from.metadata_without_link()?;
        // One directory can have several names, for example with other capital
        // letters on Windows. The system knows the one that counts. An open
        // directory whose path leads through a link now is none of ours.
        let source = from.host().canonicalize()?;
        let is_moved = |place: &Place| {
            place.root == from.root
                && place.check().is_ok()
                && place.host().canonicalize().is_ok_and(|path| path.starts_with(&source))
        };
        let places = self.open.iter_mut().flatten().filter_map(|file| match &mut file.item {
            Item::Directory { place, .. } => Some(place),
            _ => None,
        });
        let moved: Vec<_> = places.filter(|place| is_moved(place)).collect();
        std::fs::rename(from.host(), to.host())?;
        for place in moved {
            let below = place.names.get(from.names.len()..).unwrap_or_default();
            *place = Place { root: to.root.clone(), names: [&to.names, below].concat() };
        }
        Ok(())
    }

    /// The entries of a directory from a position on. Position 0 reads the
    /// directory again.
    pub fn list(&mut self, number: u32, from: u64) -> Result<&[(String, FileType)], Errno> {
        let Item::Directory { place, listing } = &mut self.get(number)?.item else {
            return Err(Errno::NOTDIR);
        };
        place.check()?;
        if from == 0 {
            *listing = vec![(".".to_owned(), FileType::Directory), ("..".to_owned(), FileType::Directory)];
            for entry in place.host().read_dir()? {
                let entry = entry?;
                // The program can only use names that are valid text.
                if let Ok(name) = entry.file_name().into_string() {
                    listing.push((name, entry.file_type()?.into()));
                }
            }
            listing[2..].sort_by(|a, b| a.0.cmp(&b.0));
        }
        Ok(listing.get(from as usize..).unwrap_or_default())
    }
}

impl From<std::fs::FileType> for FileType {
    fn from(ty: std::fs::FileType) -> Self {
        if ty.is_symlink() {
            Self::Link
        } else if ty.is_dir() {
            Self::Directory
        } else if ty.is_file() {
            Self::Regular
        } else {
            Self::Unknown
        }
    }
}

impl Stat {
    pub fn new(id: u64, found: &Metadata) -> Self {
        let time = |time: io::Result<SystemTime>| time.map_or(0, nanoseconds);
        Self {
            id,
            ty: found.file_type().into(),
            size: if found.is_dir() { 0 } else { found.len() },
            accessed: time(found.accessed()),
            modified: time(found.modified()),
        }
    }
}

/// Changes the times of a file. `flags` are the ones of preview 1.
pub(crate) fn set_times(file: &File, accessed: u64, modified: u64, flags: u16) -> Result<(), Errno> {
    let choose = |given: u64, set: bool, now: bool| match (set, now) {
        (true, true) => Err(Errno::INVAL),
        (true, false) => Ok(Some(UNIX_EPOCH + Duration::from_nanos(given))),
        (false, true) => Ok(Some(SystemTime::now())),
        (false, false) => Ok(None),
    };
    let mut times = FileTimes::new();
    if let Some(time) = choose(accessed, flags & 1 != 0, flags & 2 != 0)? {
        times = times.set_accessed(time);
    }
    if let Some(time) = choose(modified, flags & 4 != 0, flags & 8 != 0)? {
        times = times.set_modified(time);
    }
    Ok(file.set_times(times)?)
}

/// Opens a file or directory to change its times.
pub(crate) fn open_for_times(path: &std::path::Path) -> io::Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Only the right to write attributes, and the flag that is needed to
        // open a directory
        OpenOptions::new().access_mode(0x100).custom_flags(0x0200_0000).open(path)
    }
    #[cfg(not(windows))]
    File::open(path)
}

/// Removes a file or a link.
pub(crate) fn remove_file(place: &Place) -> Result<(), Errno> {
    let found = place.metadata()?;
    if found.is_dir() {
        return Err(Errno::ISDIR);
    }
    let path = place.host();
    match std::fs::remove_file(&path) {
        // On Windows a link to a directory is removed like a directory.
        Err(_) if cfg!(windows) && found.is_symlink() => Ok(std::fs::remove_dir(&path)?),
        other => Ok(other?),
    }
}

/// Nanoseconds since 1970.
pub(crate) fn nanoseconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |time| u64::try_from(time.as_nanos()).unwrap_or(u64::MAX))
}

/// A number for a path that is never 0.
pub(crate) fn number(path: &std::path::Path) -> u64 {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    hasher.finish() | 1
}

/// Works at a position and then goes back to the current one.
fn at_position<T>(
    file: &mut File,
    at: Option<u64>,
    work: impl FnOnce(&mut File) -> io::Result<T>,
) -> io::Result<T> {
    let Some(at) = at else { return work(file) };
    let old = file.stream_position()?;
    file.seek(SeekFrom::Start(at))?;
    let result = work(file);
    file.seek(SeekFrom::Start(old))?;
    result
}

fn retry(mut read: impl FnMut() -> io::Result<usize>) -> io::Result<usize> {
    loop {
        match read() {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            other => return other,
        }
    }
}
