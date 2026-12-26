//! Writing generated game files to an output directory.
//!
//! Existing files are never replaced silently: the output directory could
//! hold an original game. Before anything is written, every generated name is
//! checked against the directory's entries, ignoring ASCII case because DOS
//! file systems do. Any match is a conflict, and nothing is written unless
//! overwriting was requested. Overwriting removes the conflicting entry and
//! creates a new file, so an existing symbolic link is replaced rather than
//! followed. Other files in the directory, such as interpreter files, are
//! left alone.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::agi::OutputFile;

/// Why the output could not be written.
#[derive(Debug)]
pub enum OutputError {
    /// Entries that would be replaced, and overwriting was not requested.
    Conflicts(Vec<String>),
    /// Entries that cannot be replaced because they are directories.
    Directories(Vec<String>),
    /// Entries where the files need directories, and which are something
    /// else, such as links.
    NotDirectories(Vec<String>),
    /// A file system operation failed.
    Io { path: PathBuf, error: io::Error },
}

/// Writes `files` into `dir`, creating it if needed.
pub fn write_files(dir: &Path, files: &[OutputFile], overwrite: bool) -> Result<(), OutputError> {
    let io_error = |path: &Path| {
        let path = path.to_path_buf();
        move |error| OutputError::Io { path, error }
    };
    fs::create_dir_all(dir).map_err(io_error(dir))?;

    // Preflight: find existing entries with a generated name.
    let mut conflicts = Vec::new();
    let mut directories = Vec::new();
    for entry in fs::read_dir(dir).map_err(io_error(dir))? {
        let entry = entry.map_err(io_error(dir))?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if !files.iter().any(|f| f.name.eq_ignore_ascii_case(&name)) {
            continue;
        }
        // Does not follow symbolic links.
        let file_type = entry.file_type().map_err(io_error(&entry.path()))?;
        if file_type.is_dir() {
            directories.push(name);
        } else {
            conflicts.push(name);
        }
    }
    directories.sort();
    conflicts.sort();
    if !directories.is_empty() {
        return Err(OutputError::Directories(directories));
    }
    if !conflicts.is_empty() && !overwrite {
        return Err(OutputError::Conflicts(conflicts));
    }

    for name in &conflicts {
        let path = dir.join(name);
        fs::remove_file(&path).map_err(io_error(&path))?;
    }
    for file in files {
        let path = dir.join(file.name);
        create(&path, &file.data).map_err(io_error(&path))?;
    }
    Ok(())
}

/// Writes a new file. `create_new` fails rather than following anything that
/// appeared at this path since it was found to be free.
pub(crate) fn create(path: &Path, data: &[u8]) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> Vec<OutputFile> {
        vec![
            OutputFile {
                name: "LOGDIR",
                data: b"new logdir".to_vec(),
            },
            OutputFile {
                name: "VOL.0",
                data: b"new vol".to_vec(),
            },
        ]
    }

    fn dir(test: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/output-tests")
            .join(test);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn read(dir: &Path, name: &str) -> String {
        fs::read_to_string(dir.join(name)).unwrap()
    }

    #[test]
    fn creates_the_directory() {
        let dir = dir("creates").join("nested");
        write_files(&dir, &files(), false).unwrap();
        assert_eq!(read(&dir, "LOGDIR"), "new logdir");
        assert_eq!(read(&dir, "VOL.0"), "new vol");
    }

    #[test]
    fn refuses_conflicts_and_writes_nothing() {
        let dir = dir("refuses");
        fs::write(dir.join("vol.0"), "old vol").unwrap();
        fs::write(dir.join("SIERRA.COM"), "interpreter").unwrap();
        match write_files(&dir, &files(), false) {
            Err(OutputError::Conflicts(names)) => assert_eq!(names, ["vol.0"]),
            other => panic!("{other:?}"),
        }
        assert!(!dir.join("LOGDIR").exists());
        assert_eq!(read(&dir, "vol.0"), "old vol");
        assert_eq!(read(&dir, "SIERRA.COM"), "interpreter");
    }

    #[test]
    fn overwrites_when_asked_and_keeps_other_files() {
        let dir = dir("overwrites");
        fs::write(dir.join("LOGDIR"), "old logdir").unwrap();
        fs::write(dir.join("vol.0"), "old vol").unwrap();
        fs::write(dir.join("SIERRA.COM"), "interpreter").unwrap();
        write_files(&dir, &files(), true).unwrap();
        assert_eq!(read(&dir, "LOGDIR"), "new logdir");
        assert_eq!(read(&dir, "VOL.0"), "new vol");
        // The differently cased file is replaced, not left beside it.
        let mut names: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["LOGDIR", "SIERRA.COM", "VOL.0"]);
        assert_eq!(read(&dir, "SIERRA.COM"), "interpreter");
    }

    #[test]
    fn never_replaces_directories() {
        let dir = dir("directories");
        fs::create_dir(dir.join("LOGDIR")).unwrap();
        match write_files(&dir, &files(), true) {
            Err(OutputError::Directories(names)) => assert_eq!(names, ["LOGDIR"]),
            other => panic!("{other:?}"),
        }
        assert!(!dir.join("VOL.0").exists());
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_links_are_replaced_not_followed() {
        let dir = dir("symlinks");
        fs::write(dir.join("target"), "precious").unwrap();
        std::os::unix::fs::symlink(dir.join("target"), dir.join("LOGDIR")).unwrap();
        // A dangling link is a conflict too.
        std::os::unix::fs::symlink(dir.join("missing"), dir.join("VOL.0")).unwrap();
        match write_files(&dir, &files(), false) {
            Err(OutputError::Conflicts(names)) => assert_eq!(names, ["LOGDIR", "VOL.0"]),
            other => panic!("{other:?}"),
        }
        write_files(&dir, &files(), true).unwrap();
        assert_eq!(read(&dir, "target"), "precious");
        assert!(!dir.join("missing").exists());
        assert!(
            !fs::symlink_metadata(dir.join("LOGDIR"))
                .unwrap()
                .is_symlink()
        );
        assert_eq!(read(&dir, "LOGDIR"), "new logdir");
    }
}
