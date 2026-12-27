//! The text of the source files.
//!
//! A recording names the files it was compiled from. It can come from anyone,
//! so these paths are never opened: a path to a foreign computer would send
//! the user's credentials there. Files are only looked for below the folders
//! that the user names.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::{fs, io};

use hs_query::instructions;

use crate::view::SourceView;
use crate::{Session, SessionError, printable};

/// Largest source file
const LARGEST: u64 = 8 << 20;
/// Paths that are tried on the disk for all files of a program together
const MOST_TRIES: usize = 20_000;
/// Folders above a file that are compared
const MOST_PARTS: usize = 64;

/// Folders with source files.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    folders: Vec<PathBuf>,
}

impl Sources {
    /// Looks for files below these folders only. One that cannot be read is
    /// left out with a warning.
    #[must_use]
    pub fn new(folders: Vec<PathBuf>) -> Self {
        let usable = |folder: PathBuf| {
            let found = fs::canonicalize(&folder).and_then(|path| fs::read_dir(&path).map(|_| path));
            let warn = |error: &io::Error| {
                let folder = printable(&folder.display().to_string());
                tracing::warn!("the folder {folder} with source files cannot be read: {error}");
            };
            found.inspect_err(warn).ok()
        };
        Self { folders: folders.into_iter().filter_map(usable).collect() }
    }

    /// The place of each file of a program. `lines` are the last ones with
    /// code.
    ///
    /// The names of a program begin with folders of another computer, so only
    /// their ends can be compared. Many projects have a `src/lib.rs`, and so
    /// has the standard library. A file is taken for the name that has the
    /// most folders in common with it, and for none if there are two of them.
    pub(crate) fn resolve(&self, names: &[String], lines: &[u32]) -> Vec<Option<PathBuf>> {
        let mut places = vec![None; names.len()];
        if self.folders.is_empty() {
            return places;
        }
        // Most names begin with something that is not there at all.
        let tops: Vec<HashSet<String>> = self
            .folders
            .iter()
            .map(|folder| {
                let entries = fs::read_dir(folder).into_iter().flatten().flatten();
                entries.map(|entry| entry.file_name().to_string_lossy().to_lowercase()).collect()
            })
            .collect();
        let mut tries = 0;
        let mut owners: HashMap<PathBuf, (usize, Vec<usize>)> = HashMap::new();
        for (number, name) in names.iter().enumerate() {
            let Some((path, common)) = self.find(name, &tops, &mut tries) else { continue };
            if lines.get(number).is_some_and(|last| !has_line(&path, *last)) {
                continue;
            }
            let (best, all) = owners.entry(path).or_default();
            if common > *best {
                (*best, *all) = (common, vec![number]);
            } else if common == *best {
                all.push(number);
            }
        }
        for (path, (_, all)) in owners {
            if let [number] = all[..] {
                places[number] = Some(path);
            }
        }
        places
    }

    /// The file whose path ends like the name, and how many parts are equal.
    fn find(&self, name: &str, tops: &[HashSet<String>], tries: &mut usize) -> Option<(PathBuf, usize)> {
        let parts: Vec<_> = name.split(['/', '\\']).filter(|part| !part.is_empty() && *part != ".").collect();
        // A name with a drive, a stream or a step up is no plain name.
        let plain = parts.iter().rposition(|part| !is_plain(part)).map_or(0, |place| place + 1);
        let first = plain.max(parts.len().saturating_sub(MOST_PARTS));
        // The toolchain replaces the start of its own names. The rest must be
        // there completely.
        let library = parts.first() == Some(&"rustc") && parts.len() > 2;
        let starts = if library { 2..3 } else { first..parts.len() };
        for from in starts.filter(|from| *from >= first) {
            let relative: PathBuf = parts[from..].iter().collect();
            for (folder, top) in self.folders.iter().zip(tops) {
                if !top.contains(&parts[from].to_lowercase()) {
                    continue;
                }
                *tries += 1;
                if *tries > MOST_TRIES {
                    return None;
                }
                let Ok(path) = fs::canonicalize(folder.join(&relative)) else { continue };
                // A link can lead out of the folder.
                if path.starts_with(folder) && path.is_file() {
                    let ends = path.components().rev().zip(parts.iter().rev());
                    let common = ends.take_while(|(own, part)| {
                        own.as_os_str().to_string_lossy().eq_ignore_ascii_case(part)
                    });
                    return Some((path.clone(), common.count().max(parts.len() - from)));
                }
            }
        }
        None
    }
}

fn read(path: &Path) -> Option<String> {
    if fs::metadata(path).ok()?.len() > LARGEST {
        return None;
    }
    Some(String::from_utf8_lossy(&fs::read(path).ok()?).replace("\r\n", "\n"))
}

/// A file that is too short is another one with the same name.
fn has_line(path: &Path, last: u32) -> bool {
    read(path).is_some_and(|text| text.lines().count() >= last as usize)
}

fn is_plain(part: &str) -> bool {
    let mut components = Path::new(part).components();
    matches!((components.next(), components.next()), (Some(Component::Normal(_)), None))
        && !part.contains(':')
}

impl Session {
    /// The path of a source file on this computer, if its text can be shown.
    #[must_use]
    pub fn source_path(&self, file: u32) -> Option<&Path> {
        self.places.get(file as usize)?.as_deref()
    }

    /// The lines of a file at which a run can stop, ascending.
    #[must_use]
    pub fn code_lines(&self, file: u32) -> Vec<u32> {
        let module = self.recording().module();
        let lines = self.symbols().map(|symbols| symbols.lines_with_code(file)).unwrap_or_default();
        let mut lines: Vec<_> = lines
            .into_iter()
            .filter(|(range, _)| !instructions(module, std::slice::from_ref(range)).is_empty())
            .map(|(_, line)| line)
            .collect();
        lines.sort_unstable();
        lines.dedup();
        lines
    }

    /// The text of a source file and its lines with code.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError`] if the program has no such file, or its text
    /// was not found.
    pub fn source(&self, file: u32) -> Result<SourceView, SessionError> {
        let path = self.need_symbols()?.files().get(file as usize);
        let path = path.ok_or_else(|| SessionError::NoFile(file.to_string()))?;
        let text = self.source_path(file).and_then(read);
        let text = text.ok_or_else(|| SessionError::NoSource(path.clone()))?;
        Ok(SourceView { path: path.clone(), text, code: self.code_lines(file) })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]
mod tests {
    use super::*;

    /// A folder with files, each with its own path as the text.
    fn folder(paths: &[&str]) -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        for name in paths {
            let path = folder.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, name).unwrap();
        }
        folder
    }

    fn found(sources: &Sources, names: &[&str]) -> Vec<Option<String>> {
        let names: Vec<_> = names.iter().map(|name| (*name).to_owned()).collect();
        let places = sources.resolve(&names, &vec![1; names.len()]);
        places.into_iter().map(|place| read(&place?)).collect()
    }

    #[test]
    fn files_are_found_by_the_end_of_their_path() {
        let folder = folder(&["app/src/a.c", "app/b.c", "secret.c"]);
        let sources = Sources::new(vec![folder.path().join("app"), folder.path().join("missing")]);
        for (wanted, text) in [
            ("a.c", None),
            ("src/a.c", Some("app/src/a.c")),
            ("./src/a.c", Some("app/src/a.c")),
            ("/home/someone/app/src/a.c", Some("app/src/a.c")),
            ("C:\\work\\src\\a.c", Some("app/src/a.c")),
            ("//server/share/b.c", Some("app/b.c")),
            ("../secret.c", None),
            ("src/../../secret.c", None),
            ("src", None),
            ("b.c::$DATA", None),
            ("", None),
        ] {
            assert_eq!(found(&sources, &[wanted])[0].as_deref(), text, "{wanted}");
        }
        let secret = folder.path().join("secret.c").display().to_string();
        assert_eq!(found(&sources, &[&secret]), [None]);
        assert_eq!(found(&Sources::default(), &["src/a.c"]), [None]);
    }

    #[test]
    fn a_file_belongs_to_one_name() {
        let folder = folder(&["app/src/lib.rs", "app/src/env.rs"]);
        let sources = Sources::new(vec![folder.path().join("app")]);
        let own = "/home/someone/app/src/lib.rs";
        let text = Some("app/src/lib.rs".to_owned());
        // The standard library has files with the same names.
        let library = "/rustc/0123456789/library/std/src/lib.rs";
        for names in [[library, "/other/src/lib.rs", own], [own, "/other/src/lib.rs", library]] {
            let expected = names.map(|name| if name == own { text.clone() } else { None });
            assert_eq!(found(&sources, &names), expected);
        }
        assert_eq!(found(&sources, &["/rustc/0123456789/library/std/src/env.rs"]), [None]);
        assert_eq!(found(&sources, &["/one/src/lib.rs", "/two/src/lib.rs"]), [None, None]);
        // The program has code on a line that the file does not have.
        let places = sources.resolve(&[own.to_owned()], &[2]);
        assert_eq!(places, [None]);
        // The folder can be the one with the sources of the library.
        let library = self::folder(&["library/std/src/env.rs"]);
        let sources = Sources::new(vec![library.path().into()]);
        let text = found(&sources, &["/rustc/0123456789/library/std/src/env.rs"]);
        assert_eq!(text, [Some("library/std/src/env.rs".to_owned())]);
    }

    #[test]
    fn files_that_are_too_large_are_not_shown() {
        let folder = folder(&["a.c"]);
        fs::write(folder.path().join("a.c"), vec![b'\n'; LARGEST as usize + 1]).unwrap();
        assert_eq!(found(&Sources::new(vec![folder.path().into()]), &["a.c"]), [None]);
    }

    #[test]
    fn many_long_names_take_no_time() {
        let folder = folder(&["a/b.c"]);
        let long = "a/".repeat(1_900);
        let names: Vec<_> = (0..10_000).map(|number| format!("{long}{number}.c")).collect();
        let lines = vec![1; names.len()];
        let start = std::time::Instant::now();
        assert!(Sources::default().resolve(&names, &lines).iter().all(Option::is_none));
        assert!(Sources::new(vec![folder.path().into()]).resolve(&names, &lines).iter().all(Option::is_none));
        assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_does_not_lead_out_of_the_folder() {
        let folder = folder(&["app/a.c", "secret.c"]);
        std::os::unix::fs::symlink(folder.path().join("secret.c"), folder.path().join("app/b.c")).unwrap();
        let sources = Sources::new(vec![folder.path().join("app")]);
        assert_eq!(found(&sources, &["a.c", "b.c"]), [Some("app/a.c".to_owned()), None]);
    }
}
