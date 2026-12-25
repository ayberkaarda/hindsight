//! The text of the source files.
//!
//! A recording names the files it was compiled from. It can come from anyone,
//! so these paths are never opened: a path to a foreign computer would send
//! the user's credentials there. Files are only looked for below the folders
//! that the user names.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::view::SourceView;
use crate::{Session, SessionError};

/// Largest source file
const LARGEST: u64 = 8 << 20;

/// Folders with source files.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    folders: Vec<PathBuf>,
}

impl Sources {
    /// Looks for files below these folders only.
    #[must_use]
    pub fn new(folders: Vec<PathBuf>) -> Self {
        // Links lead to a path outside only if the folder itself is one.
        let folders = folders.into_iter().filter_map(|folder| fs::canonicalize(folder).ok()).collect();
        Self { folders }
    }

    /// Whether the text of a file can be read.
    pub(crate) fn has(&self, path: &str) -> bool {
        self.find(path).is_some()
    }

    /// The file whose path ends like the wanted one, with as many folders in
    /// common as possible.
    fn find(&self, wanted: &str) -> Option<PathBuf> {
        let parts: Vec<_> =
            wanted.split(['/', '\\']).filter(|part| !part.is_empty() && *part != ".").collect();
        // A name with a drive, a stream or a step up is no plain name.
        let from = parts.iter().rposition(|part| !is_plain(part)).map_or(0, |place| place + 1);
        (from..parts.len()).find_map(|from| {
            let relative: PathBuf = parts[from..].iter().collect();
            self.folders.iter().find_map(|folder| {
                let path = fs::canonicalize(folder.join(&relative)).ok()?;
                (path.starts_with(folder) && path.is_file()).then_some(path)
            })
        })
    }

    fn read(&self, wanted: &str) -> Option<String> {
        let path = self.find(wanted)?;
        if fs::metadata(&path).ok()?.len() > LARGEST {
            return None;
        }
        Some(String::from_utf8_lossy(&fs::read(path).ok()?).replace("\r\n", "\n"))
    }
}

fn is_plain(part: &str) -> bool {
    let mut components = Path::new(part).components();
    matches!((components.next(), components.next()), (Some(Component::Normal(_)), None))
        && !part.contains(':')
}

impl Session {
    /// The path of a source file on this computer, if its text can be shown.
    #[must_use]
    pub fn source_path(&self, file: u32) -> Option<PathBuf> {
        self.sources.find(self.symbols()?.files().get(file as usize)?)
    }

    /// The text of a source file and its lines with code.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError`] if the program has no such file, or its text
    /// was not found.
    pub fn source(&self, file: u32) -> Result<SourceView, SessionError> {
        let symbols = self.need_symbols()?;
        let path =
            symbols.files().get(file as usize).ok_or_else(|| SessionError::NoFile(file.to_string()))?;
        let text = self.sources.read(path).ok_or_else(|| SessionError::NoSource(path.clone()))?;
        Ok(SourceView { path: path.clone(), text, code: symbols.lines_with_code(file) })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]
mod tests {
    use super::*;

    #[test]
    fn files_are_found_by_the_end_of_their_path() {
        let folder = tempfile::tempdir().unwrap();
        for (path, text) in [("app/src/a.c", "a"), ("app/b.c", "b\r\n"), ("secret.c", "secret")] {
            let path = folder.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let sources = Sources::new(vec![folder.path().join("app"), folder.path().join("missing")]);
        for (wanted, text) in [
            ("a.c", None),
            ("src/a.c", Some("a")),
            ("./src/a.c", Some("a")),
            ("/home/someone/app/src/a.c", Some("a")),
            ("C:\\work\\src\\a.c", Some("a")),
            ("//server/share/b.c", Some("b\n")),
            ("b.c", Some("b\n")),
            ("../secret.c", None),
            ("src/../../secret.c", None),
            ("src", None),
            ("b.c::$DATA", None),
            ("", None),
        ] {
            assert_eq!(sources.read(wanted).as_deref(), text, "{wanted}");
        }
        let secret = folder.path().join("secret.c").display().to_string();
        assert_eq!(sources.read(&secret), None);
    }
}
