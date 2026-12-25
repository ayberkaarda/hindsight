//! Creates, reads, lists, renames and removes files in the directory `/data`.

use std::fs;
use std::io::{Read, Result, Seek, SeekFrom, Write};

fn main() -> Result<()> {
    fs::create_dir("/data/notes")?;
    for number in 0..5 {
        fs::write(format!("/data/notes/{number}.txt"), format!("note {number}\n").repeat(100))?;
    }
    fs::rename("/data/notes/0.txt", "/data/notes/first.txt")?;
    fs::remove_file("/data/notes/1.txt")?;

    let mut log = fs::OpenOptions::new().append(true).create(true).open("/data/notes/log")?;
    writeln!(log, "one")?;
    writeln!(log, "two")?;
    drop(log);

    let mut file = fs::File::options().read(true).write(true).open("/data/notes/log")?;
    file.seek(SeekFrom::Start(4))?;
    file.write_all(b"TWO")?;
    file.seek(SeekFrom::Start(0))?;
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    assert_eq!(text, "one\nTWO\n");

    let mut entries: Vec<_> = fs::read_dir("/data/notes")?.collect::<Result<_>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in &entries {
        println!("{} {}", entry.file_name().display(), entry.metadata()?.len());
    }
    assert!(fs::read("/data/../secret").is_err());
    assert!(fs::read("/data/missing").is_err());
    fs::remove_dir_all("/data/notes")?;
    Ok(())
}
