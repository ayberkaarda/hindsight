//! Paths of the program inside the directories it may see.
//!
//! The program must not leave these directories. Links are never followed, so
//! the position of a path can be computed from its text, and `..` cannot lead
//! out through a link. An open directory is only a path here, and the program
//! can rename what the path goes through. So each use checks every part again,
//! and links cannot be renamed. Another process that replaces a directory by a
//! link at the same moment is not covered.

use std::fs::Metadata;
use std::path::PathBuf;

use crate::errno::Errno;

/// A directory that the program may see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Directory {
    /// The directory on this computer
    pub host: PathBuf,
    /// The name the program uses for it
    pub guest: String,
}

/// A place below one of the directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    /// The directory on this computer
    pub root: PathBuf,
    /// Names below it, without `.` and `..`
    pub names: Vec<String>,
}

impl Place {
    /// The place that a path of the program means, seen from here. All parts
    /// but the last must be directories.
    pub fn join(&self, path: &[u8]) -> Result<Self, Errno> {
        let path = std::str::from_utf8(path).map_err(|_| Errno::INVAL)?;
        if path.is_empty() {
            return Err(Errno::NOENT);
        }
        if path.starts_with('/') {
            return Err(Errno::NOTCAPABLE);
        }
        self.check()?;
        let mut place = self.clone();
        for name in path.split('/') {
            // A name behind this one means that this one is a directory.
            match name {
                "" | "." => {}
                ".." => {
                    place.check_directory()?;
                    place.names.pop().ok_or(Errno::NOTCAPABLE)?;
                }
                name if is_plain(name) => {
                    place.check_directory()?;
                    place.names.push(name.to_owned());
                }
                _ => return Err(Errno::NOENT),
            }
        }
        if means_directory(path.as_bytes()) && place.metadata().is_ok_and(|found| !found.is_dir()) {
            return Err(Errno::NOTDIR);
        }
        Ok(place)
    }

    /// Checks that every part of an open directory is still a directory and
    /// not a link. The directories above the first one can also be inside of
    /// another given directory.
    pub fn check(&self) -> Result<(), Errno> {
        if self.root.canonicalize()? != self.root {
            return Err(Errno::NOTCAPABLE);
        }
        let mut place = Self { root: self.root.clone(), names: Vec::new() };
        place.check_directory()?;
        for name in &self.names {
            place.names.push(name.clone());
            place.check_directory()?;
        }
        Ok(())
    }

    /// The path on this computer.
    pub fn host(&self) -> PathBuf {
        let mut path = self.root.clone();
        path.extend(&self.names);
        path
    }

    /// Information about the place itself, even if it is a link.
    pub fn metadata(&self) -> Result<Metadata, Errno> {
        Ok(self.host().symlink_metadata()?)
    }

    /// The same, but a link is an error.
    pub fn metadata_without_link(&self) -> Result<Metadata, Errno> {
        let found = self.metadata()?;
        if found.is_symlink() { Err(Errno::LOOP) } else { Ok(found) }
    }

    fn check_directory(&self) -> Result<(), Errno> {
        if self.metadata_without_link()?.is_dir() { Ok(()) } else { Err(Errno::NOTDIR) }
    }
}

/// Whether a path can only mean a directory, like `name/` or `name/.`.
pub(crate) fn means_directory(path: &[u8]) -> bool {
    matches!(path.rsplit(|byte| *byte == b'/').next(), Some(b"" | b"."))
}

/// Whether a name means a file in its directory and nothing else.
fn is_plain(name: &str) -> bool {
    if name.contains('\0') {
        return false;
    }
    if !cfg!(windows) {
        return true;
    }
    // On Windows some names are drives, streams, devices or other spellings
    // of a different file.
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_ascii_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix).is_some_and(|rest| {
            let mut rest = rest.chars();
            matches!((rest.next(), rest.next()), (Some('0'..='9' | '¹' | '²' | '³'), None))
        })
    };
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || numbered("COM")
        || numbered("LPT");
    !device
        && !name.ends_with(['.', ' '])
        && !name.contains(|c: char| c < ' ' || matches!(c, '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*'))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]
mod tests {
    use super::*;

    fn root() -> (tempfile::TempDir, Place) {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(folder.path().join("a/b")).unwrap();
        std::fs::write(folder.path().join("a/file"), "x").unwrap();
        let place = Place { root: folder.path().canonicalize().unwrap(), names: Vec::new() };
        (folder, place)
    }

    #[test]
    fn paths_stay_inside() {
        let (_folder, root) = root();
        let names = |path: &str| root.join(path.as_bytes()).map(|place| place.names.join("/"));
        assert_eq!(names("a/b/../file"), Ok("a/file".to_owned()));
        assert_eq!(names("./a//b/"), Ok("a/b".to_owned()));
        assert_eq!(names("new"), Ok("new".to_owned()));
        assert_eq!(names("."), Ok(String::new()));
        for outside in ["..", "a/../..", "a/b/../../../x", "/etc/passwd", "/"] {
            assert_eq!(names(outside), Err(Errno::NOTCAPABLE), "{outside}");
        }
        assert_eq!(names("missing/../a"), Err(Errno::NOENT));
        assert_eq!(names("a/file/x"), Err(Errno::NOTDIR));
        assert_eq!(names("a/file/"), Err(Errno::NOTDIR));
        assert_eq!(names("a/file/."), Err(Errno::NOTDIR));
        assert_eq!(names(""), Err(Errno::NOENT));
        assert_eq!(names("a\0b"), Err(Errno::NOENT));
        assert_eq!(root.join(&[0xff]), Err(Errno::INVAL));
        // From a directory below, the same root is the border.
        let below = root.join(b"a/b").unwrap();
        assert_eq!(below.join(b"../..").unwrap().names, Vec::<String>::new());
        assert_eq!(below.join(b"../../.."), Err(Errno::NOTCAPABLE));
    }

    #[cfg(windows)]
    #[test]
    fn windows_names_with_a_special_meaning() {
        let (_folder, root) = root();
        for name in
            ["C:", "a\\b", "..\\x", "file:stream", "NUL", "nul.txt", "Com1", "con .x", "end.", "end ", "a?"]
        {
            assert_eq!(root.join(name.as_bytes()), Err(Errno::NOENT), "{name}");
        }
        for name in ["common", "com10", "nullable", ".hidden", "a b"] {
            assert!(root.join(name.as_bytes()).is_ok(), "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed() {
        let (folder, root) = root();
        std::os::unix::fs::symlink("/", folder.path().join("out")).unwrap();
        assert_eq!(root.join(b"out/etc"), Err(Errno::LOOP));
        let link = root.join(b"out").unwrap();
        assert_eq!(link.metadata_without_link().err(), Some(Errno::LOOP));
        assert!(link.metadata().unwrap().is_symlink());
    }
}
