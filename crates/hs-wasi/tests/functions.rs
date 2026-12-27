//! Calls the functions directly, without a program.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a test stops at the first surprise")]

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use hs_record::{Guest, Host, Reply};
use hs_vm::{Extern, Limits, MemoryType, Module, Store};
use hs_wasi::{Config, Directory, Wasi};

const IMPORTS: [(&str, &str); 17] = [
    ("path_open", "i32 i32 i32 i32 i32 i64 i64 i32 i32"),
    ("path_create_directory", "i32 i32 i32"),
    ("path_rename", "i32 i32 i32 i32 i32 i32"),
    ("path_unlink_file", "i32 i32 i32"),
    ("path_filestat_set_times", "i32 i32 i32 i32 i64 i64 i32"),
    ("fd_read", "i32 i32 i32 i32"),
    ("fd_write", "i32 i32 i32 i32"),
    ("fd_readdir", "i32 i32 i32 i64 i32"),
    ("fd_filestat_set_size", "i32 i64"),
    ("fd_filestat_get", "i32 i32"),
    ("fd_fdstat_set_flags", "i32 i32"),
    ("fd_sync", "i32"),
    ("fd_close", "i32"),
    ("fd_seek", "i32 i64 i32 i32"),
    ("random_get", "i32 i32"),
    ("poll_oneoff", "i32 i32 i32 i32"),
    ("fd_prestat_get", "i32 i32"),
];

const FAULT: u16 = 21;
const INTR: u16 = 27;
const INVAL: u16 = 28;
const ISDIR: u16 = 31;
const LOOP: u16 = 32;
const NOENT: u16 = 44;
const NOTDIR: u16 = 54;
const NOTCAPABLE: u16 = 76;

const CREATE: u64 = 1;
const DIRECTORY: u64 = 2;
const TRUNCATE: u64 = 8;
const APPEND: u64 = 1;
const READ: u64 = 1 << 1;
const WRITE: u64 = 1 << 6;

/// Where paths, buffers and results are put in the memory.
const PATH: u64 = 1024;
const OTHER_PATH: u64 = 2048;
const LIST: u64 = 3072;
const RESULT: u64 = 4096;
const BUFFER: u64 = 8192;

struct System {
    wasi: Wasi,
    store: Store,
    memory: u32,
}

impl System {
    fn new(directories: &[(&Path, &str)]) -> Self {
        let directories = directories
            .iter()
            .map(|(host, guest)| Directory { host: host.into(), guest: (*guest).to_owned() });
        Self::with(Config { directories: directories.collect(), ..Config::new("test") })
    }

    fn with(config: Config) -> Self {
        let imports: String = IMPORTS
            .iter()
            .map(|(name, params)| {
                format!("(import \"wasi_snapshot_preview1\" \"{name}\" (func (param {params}) (result i32)))")
            })
            .collect();
        let module = Module::new(&wat::parse_str(format!("(module {imports})")).unwrap()).unwrap();
        let config = Config {
            input: Box::new(std::io::empty()),
            output: Box::new(std::io::sink()),
            errors: Box::new(std::io::sink()),
            ..config
        };
        let mut store = Store::new(Limits::default());
        let memory = store.add_memory(MemoryType { initial: 1100, maximum: None }).unwrap();
        let Extern::Memory(memory) = memory else { panic!("no memory") };
        Self { wasi: Wasi::new(&module, config).unwrap(), store, memory }
    }

    fn call(&mut self, name: &str, arguments: &[u64]) -> Result<(), u16> {
        let import = IMPORTS.iter().position(|(known, _)| *known == name).unwrap();
        let mut guest = Guest::new(self.store.memory_mut(self.memory));
        match self.wasi.call(import as u32, arguments, &mut guest) {
            Reply::Results(results) if results == [0] => Ok(()),
            Reply::Results(results) => Err(results[0] as u16),
            Reply::Exit(_) => panic!("the program ended"),
        }
    }

    fn put(&mut self, address: u64, bytes: &[u8]) {
        self.store.memory_mut(self.memory).unwrap().write(address as u32, bytes).unwrap();
    }

    fn bytes(&self, address: u64, length: usize) -> &[u8] {
        &self.store.memory(self.memory).unwrap().bytes()[address as usize..][..length]
    }

    fn result(&self) -> u64 {
        u64::from(u32::from_le_bytes(self.bytes(RESULT, 4).try_into().unwrap()))
    }

    /// A call whose first path follows after the directory.
    fn at(&mut self, name: &str, directory: u64, path: &str) -> Result<(), u16> {
        self.put(PATH, path.as_bytes());
        self.call(name, &[directory, PATH, path.len() as u64])
    }

    fn open(&mut self, directory: u64, path: &str, how: u64, rights: u64, flags: u64) -> Result<u64, u16> {
        self.put(PATH, path.as_bytes());
        let all = [directory, 0, PATH, path.len() as u64, how, rights, rights, flags, RESULT];
        self.call("path_open", &all).map(|()| self.result())
    }

    fn rename(&mut self, directory: u64, from: &str, to: &str) -> Result<(), u16> {
        self.put(PATH, from.as_bytes());
        self.put(OTHER_PATH, to.as_bytes());
        let all = [directory, PATH, from.len() as u64, directory, OTHER_PATH, to.len() as u64];
        self.call("path_rename", &all)
    }

    fn list(&mut self, directory: u64) -> Result<Vec<String>, u16> {
        self.call("fd_readdir", &[directory, BUFFER, 4096, 0, RESULT])?;
        let mut rest = self.bytes(BUFFER, self.result() as usize);
        let mut names = Vec::new();
        while !rest.is_empty() {
            let length = u32::from_le_bytes(rest[16..20].try_into().unwrap()) as usize;
            names.push(String::from_utf8(rest[24..24 + length].to_vec()).unwrap());
            rest = &rest[24 + length..];
        }
        Ok(names)
    }

    fn write(&mut self, file: u64, text: &str) -> Result<(), u16> {
        self.put(BUFFER, text.as_bytes());
        self.put(LIST, &[(BUFFER as u32).to_le_bytes(), (text.len() as u32).to_le_bytes()].concat());
        self.call("fd_write", &[file, LIST, 1, RESULT])
    }

    fn read(&mut self, file: u64) -> Result<String, u16> {
        self.put(LIST, &[(BUFFER as u32).to_le_bytes(), 100_u32.to_le_bytes()].concat());
        self.call("fd_read", &[file, LIST, 1, RESULT])?;
        Ok(String::from_utf8(self.bytes(BUFFER, self.result() as usize).to_vec()).unwrap())
    }
}

/// The first directory given to the program.
const ROOT: u64 = 3;

/// A link to a directory. A junction needs no special right on Windows.
fn link(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        // `mklink` takes a slash for an option.
        let plain = |path: &Path| path.display().to_string().replace('/', "\\");
        let all = ["/C", "mklink", "/J", &plain(link), &plain(target)];
        let done = std::process::Command::new("cmd").args(all).output();
        assert!(done.unwrap().status.success());
    }
}

/// `inside` with a link to `outside`, which holds `b/secret.txt`.
fn with_link() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir_all(folder.path().join("inside/sub/b")).unwrap();
    fs::create_dir_all(folder.path().join("outside/b")).unwrap();
    fs::write(folder.path().join("outside/b/secret.txt"), "secret").unwrap();
    link(&folder.path().join("outside"), &folder.path().join("inside/link"));
    folder
}

#[test]
fn an_open_directory_cannot_become_a_link() {
    let folder = with_link();
    let mut system = System::new(&[(&folder.path().join("inside"), "/")]);
    system.at("path_create_directory", ROOT, "a").unwrap();
    system.at("path_create_directory", ROOT, "a/b").unwrap();
    let outer = system.open(ROOT, "a", DIRECTORY, READ, 0).unwrap();
    let inner = system.open(ROOT, "a/b", DIRECTORY, READ, 0).unwrap();
    system.rename(ROOT, "a", "old").unwrap();
    // The program cannot do it.
    assert_eq!(system.rename(ROOT, "link", "a"), Err(LOOP));
    // Someone else did it.
    fs::rename(folder.path().join("inside/old"), folder.path().join("inside/gone")).unwrap();
    link(&folder.path().join("outside"), &folder.path().join("inside/old"));
    for directory in [outer, inner] {
        assert_eq!(system.list(directory), Err(LOOP));
        assert_eq!(system.call("fd_filestat_get", &[directory, BUFFER]), Err(LOOP));
        assert_eq!(system.open(directory, "secret.txt", 0, READ, 0), Err(LOOP));
        assert_eq!(system.open(directory, "new.txt", CREATE, WRITE, 0), Err(LOOP));
        assert_eq!(system.at("path_create_directory", directory, "new"), Err(LOOP));
    }
    assert_eq!(fs::read_dir(folder.path().join("outside")).unwrap().count(), 1);
}

#[test]
fn a_given_directory_inside_of_another_one_cannot_become_a_link() {
    let folder = with_link();
    let inside = folder.path().join("inside");
    let mut system = System::new(&[(&inside, "/"), (&inside.join("sub"), "/sub")]);
    assert_eq!(system.list(ROOT + 1).unwrap(), [".", "..", "b"]);
    system.rename(ROOT, "sub", "old").unwrap();
    assert_eq!(system.list(ROOT + 1), Err(NOENT));
    link(&folder.path().join("outside"), &inside.join("sub"));
    assert_eq!(system.list(ROOT + 1), Err(NOTCAPABLE));
    assert_eq!(system.open(ROOT + 1, "b/secret.txt", 0, READ, 0), Err(NOTCAPABLE));
}

#[test]
fn links_are_visible_but_lead_nowhere() {
    let folder = with_link();
    let mut system = System::new(&[(&folder.path().join("inside"), "/")]);
    assert_eq!(system.list(ROOT).unwrap(), [".", "..", "link", "sub"]);
    assert_eq!(system.open(ROOT, "link", DIRECTORY, READ, 0), Err(LOOP));
    assert_eq!(system.open(ROOT, "link/b/secret.txt", 0, READ, 0), Err(LOOP));
    assert_eq!(system.open(ROOT, "link/../sub", DIRECTORY, READ, 0), Err(LOOP));
    system.at("path_unlink_file", ROOT, "link").unwrap();
    assert!(folder.path().join("outside/b/secret.txt").exists());
}

#[test]
fn a_renamed_directory_stays_open() {
    let folder = tempfile::tempdir().unwrap();
    let mut system = System::new(&[(folder.path(), "/")]);
    system.at("path_create_directory", ROOT, "a").unwrap();
    system.at("path_create_directory", ROOT, "a/b").unwrap();
    let directory = system.open(ROOT, "a/b", DIRECTORY, READ, 0).unwrap();
    system.rename(ROOT, "a", "z").unwrap();
    system.at("path_create_directory", ROOT, "a").unwrap();
    system.at("path_create_directory", directory, "c").unwrap();
    assert!(folder.path().join("z/b/c").exists());
}

/// A name with a slash behind it is a directory.
#[test]
fn a_slash_at_the_end() {
    let folder = tempfile::tempdir().unwrap();
    let mut system = System::new(&[(folder.path(), "/")]);
    for path in ["new/", "new/."] {
        assert_eq!(system.open(ROOT, path, CREATE, WRITE, 0), Err(ISDIR), "{path}");
        assert_eq!(system.open(ROOT, path, 0, READ, 0), Err(NOENT), "{path}");
    }
    assert_eq!(system.list(ROOT).unwrap(), [".", ".."]);
    system.open(ROOT, "file", CREATE, WRITE, 0).unwrap();
    for (from, to) in [("file", "other/"), ("file", "other/."), ("file/", "other")] {
        assert_eq!(system.rename(ROOT, from, to), Err(NOTDIR), "{from} to {to}");
    }
    assert_eq!(system.open(ROOT, "file/", CREATE, WRITE, 0), Err(NOTDIR));
    assert_eq!(system.list(ROOT).unwrap(), [".", "..", "file"]);
    system.at("path_create_directory", ROOT, "folder/").unwrap();
    system.rename(ROOT, "folder/", "other/").unwrap();
    system.open(ROOT, "other/", DIRECTORY, READ, 0).unwrap();
}

/// Windows does not distinguish capital letters, most other systems do.
#[test]
fn a_renamed_directory_stays_open_under_another_spelling() {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir_all(folder.path().join("Data/Sub")).unwrap();
    fs::create_dir(folder.path().join("Database")).unwrap();
    let mut system = System::new(&[(folder.path(), "/")]);
    let open = ["Data", "DATA/sub", "Database"].map(|path| system.open(ROOT, path, DIRECTORY, READ, 0));
    if open[1] == Err(NOENT) {
        return;
    }
    system.rename(ROOT, "data", "moved").unwrap();
    for (directory, name) in open.into_iter().zip(["moved/a", "moved/Sub/b", "Database/c"]) {
        let new = name.rsplit('/').next().unwrap();
        system.at("path_create_directory", directory.unwrap(), new).unwrap();
        assert!(folder.path().join(name).exists(), "{name}");
    }
}

#[test]
fn appending() {
    let folder = tempfile::tempdir().unwrap();
    let mut system = System::new(&[(folder.path(), "/")]);
    let path = folder.path().join("log");
    let file = system.open(ROOT, "log", CREATE | TRUNCATE, READ | WRITE, APPEND).unwrap();
    system.write(file, "one ").unwrap();
    system.call("fd_seek", &[file, 0, 0, RESULT]).unwrap();
    system.write(file, "two ").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "one two ");
    system.call("fd_filestat_set_size", &[file, 4]).unwrap();
    system.write(file, "three").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "one three");
    system.call("fd_fdstat_set_flags", &[file, 0]).unwrap();
    system.call("fd_seek", &[file, 0, 0, RESULT]).unwrap();
    system.write(file, "ONE").unwrap();
    assert_eq!(system.read(file).unwrap(), " three");
    system.open(ROOT, "log", TRUNCATE, WRITE, APPEND).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "");
}

#[test]
fn unusual_requests() {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("file"), "text").unwrap();
    fs::create_dir(folder.path().join("folder")).unwrap();
    let mut system = System::new(&[(folder.path(), "/")]);

    // Reading a directory from far behind its end
    for position in [100, u64::MAX - 1, u64::MAX] {
        system.call("fd_readdir", &[ROOT, BUFFER, 4096, position, RESULT]).unwrap();
        assert_eq!(system.result(), 0);
    }
    let file = system.open(ROOT, "file", 0, READ, 0).unwrap();
    system.call("fd_sync", &[file]).unwrap();
    assert_eq!(system.open(ROOT, "folder", 0, READ | WRITE, 0), Err(ISDIR));
    for name in ["file", "folder"] {
        system.put(PATH, name.as_bytes());
        let one_second = 1_000_000_000;
        let all = [ROOT, 0, PATH, name.len() as u64, one_second, one_second, 1 | 4];
        system.call("path_filestat_set_times", &all).unwrap();
        let modified = fs::metadata(folder.path().join(name)).unwrap().modified().unwrap();
        assert_eq!(modified.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(), 1);
    }

    assert_eq!(system.call("random_get", &[BUFFER, 64 << 20]), Err(INVAL));
    // The program cannot get less than it asked for.
    system.call("random_get", &[BUFFER, 40 << 20]).unwrap();
    assert_ne!(system.bytes(BUFFER + (40 << 20) - 32, 32), [0; 32]);
    assert_eq!(system.call("random_get", &[u64::from(u32::MAX), 8]), Err(FAULT));
    system.call("random_get", &[BUFFER, 32]).unwrap();
    assert_ne!(system.bytes(BUFFER, 32), [0; 32]);

    // A list of buffers outside of the memory
    assert_eq!(system.call("fd_read", &[file, u64::from(u32::MAX) - 3, 1, RESULT]), Err(FAULT));
    assert_eq!(system.call("fd_read", &[file, LIST, 1 << 30, RESULT]), Err(INVAL));
    assert_eq!(system.call("poll_oneoff", &[LIST, BUFFER, 0, RESULT]), Err(INVAL));
}

/// A recording has a limit for the separate writes of one call.
#[test]
fn many_small_buffers() {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("file"), vec![7; 200_000]).unwrap();
    let mut system = System::new(&[(folder.path(), "/")]);
    let file = system.open(ROOT, "file", 0, READ, 0).unwrap();
    // Empty buffers do not count: a result of 0 would be the end of the file.
    let (list, start, count) = (1 << 20, 8 << 20, 200_000_u32);
    let buffers = (0..count).flat_map(|index| [start, 0, start + index, 1]);
    system.put(list, &buffers.flat_map(u32::to_le_bytes).collect::<Vec<_>>());
    let mut all = 0;
    for _ in 0..3 {
        system.call("fd_read", &[file, list, 2 * u64::from(count), RESULT]).unwrap();
        assert_eq!(system.result(), 65_536);
        all += system.result();
    }
    system.call("fd_read", &[file, list, 2 * u64::from(count), RESULT]).unwrap();
    assert_eq!(all + system.result(), 200_000);
    assert!(system.bytes(u64::from(start), 65_536).iter().all(|byte| *byte == 7));
    assert_eq!(system.bytes(u64::from(start), 65_537)[65_536], 0);

    // The same for events: file 0 is always ready.
    let mut one = [0; 48];
    one[8] = 1;
    system.put(list, &one.repeat(100_000));
    system.call("poll_oneoff", &[list, u64::from(start), 100_000, RESULT]).unwrap();
    assert_eq!(system.result(), 65_536);
}

#[test]
fn waiting_ends_with_the_first_clock() {
    let mut system = System::new(&[]);
    let mut asked = vec![0; 96];
    for (index, (user, milliseconds)) in [(7_u64, 5_000_u64), (9, 5)].into_iter().enumerate() {
        let one = &mut asked[index * 48..][..48];
        one[..8].copy_from_slice(&user.to_le_bytes());
        one[16] = 1;
        one[24..32].copy_from_slice(&(milliseconds * 1_000_000).to_le_bytes());
    }
    system.put(LIST, &asked);
    let start = Instant::now();
    system.call("poll_oneoff", &[LIST, BUFFER, 2, RESULT]).unwrap();
    assert!((5..4_000).contains(&start.elapsed().as_millis()));
    assert_eq!((system.result(), system.bytes(BUFFER, 8)), (1, &9_u64.to_le_bytes()[..]));
}

#[test]
fn waiting_ends_with_the_recording() {
    static STOP: AtomicBool = AtomicBool::new(false);
    let mut system = System::with(Config { stop: Some(&STOP), ..Config::new("test") });
    let mut one = [0; 48];
    one[16] = 1;
    one[24..32].copy_from_slice(&60_000_000_000_u64.to_le_bytes());
    system.put(LIST, &one);
    let start = Instant::now();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(100));
            STOP.store(true, Ordering::Relaxed);
        });
        assert_eq!(system.call("poll_oneoff", &[LIST, BUFFER, 1, RESULT]), Err(INTR));
    });
    assert!((100..20_000).contains(&start.elapsed().as_millis()));
}
