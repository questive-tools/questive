//! The Questive compiler library used by `qvc`.
//!
//! The frontend loads a program from its main source file and the files it
//! imports ([`load`]), decoding each ([`source`]), tokenizing it ([`lexer`])
//! and parsing it ([`parser`]). It checks the program ([`check`]), reading
//! the resource files it declares, and produces an engine-independent
//! [`game::Game`]. The [`agi`] backend compiles that to AGI 2 game files.

pub mod agi;
pub mod ast;
pub mod check;
pub mod diagnostic;
pub mod fold;
pub mod game;
pub mod lexer;
pub mod load;
pub mod output;
pub mod parser;
pub mod source;

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

pub use check::{Entry, EntryKind};
pub use diagnostic::{Diagnostic, Report, Severity};
pub use game::Game;
pub use source::{SourceFile, SourceMap, Span};

/// Reads resource files and lists directories of frames, given the
/// directory of the source file that declares them, which is the directory
/// of the source file's identity (see [`load::Host`]), and a path relative
/// to it. The path has already been checked to be a plain relative path
/// using `/` separators.
///
/// A closure that reads files is a `ResourceHost` that cannot list
/// directories.
pub trait ResourceHost {
    /// Reads a file.
    fn read(&mut self, dir: &Path, path: &str) -> io::Result<Vec<u8>>;

    /// Lists a directory's own entries, in any order, following symbolic
    /// links to find what each is.
    fn list(&mut self, _dir: &Path, _path: &str) -> io::Result<Vec<Entry>> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "directories cannot be listed here",
        ))
    }
}

impl<F: FnMut(&Path, &str) -> io::Result<Vec<u8>>> ResourceHost for F {
    fn read(&mut self, dir: &Path, path: &str) -> io::Result<Vec<u8>> {
        self(dir, path)
    }
}

/// A resource host, as passed to [`check_program`].
pub type ReadResource<'a> = dyn ResourceHost + 'a;

/// Resource files and directories, from the files of a loaded program: each
/// path is relative to the directory of the source file whose span is given.
struct SourceFiles<'a, 'b> {
    files: &'a SourceMap,
    identities: &'a [PathBuf],
    host: &'a mut ReadResource<'b>,
}

impl SourceFiles<'_, '_> {
    fn dir(&self, at: Span) -> &Path {
        let file = self
            .files
            .file_of(at)
            .expect("a resource path is in a source file");
        let identity = &self.identities[file.index()];
        identity.parent().unwrap_or(Path::new(""))
    }
}

impl check::Files for SourceFiles<'_, '_> {
    fn read(&mut self, at: Span, path: &str) -> io::Result<Vec<u8>> {
        let dir = self.dir(at).to_path_buf();
        self.host.read(&dir, path)
    }

    fn list(&mut self, at: Span, path: &str) -> io::Result<Vec<Entry>> {
        let dir = self.dir(at).to_path_buf();
        self.host.list(&dir, path)
    }
}

/// Loads a program from its main source file and the files it imports,
/// read through `host`, and checks it, reading the resource files it
/// declares with `read`.
///
/// Returns the checked game, which is `None` if the report contains errors,
/// and the report of all diagnostics, which may contain warnings either way.
pub fn check_program(
    main: load::Main,
    host: &mut dyn load::Host,
    read: &mut ReadResource,
) -> (Option<Game>, Report) {
    let (game, report, _) = check_loaded(main, host, read);
    (game, report)
}

/// Checks a program as [`check_program`] does, also returning the identities
/// of its source files, by index.
fn check_loaded(
    main: load::Main,
    host: &mut dyn load::Host,
    read: &mut ReadResource,
) -> (Option<Game>, Report, Vec<PathBuf>) {
    let (loaded, mut report) = load::load(main, host);
    let Some(loaded) = loaded else {
        return (None, report, Vec::new());
    };
    let mut files = SourceFiles {
        files: &report.files,
        identities: &loaded.identities,
        host: read,
    };
    let (game, diagnostics) = check::check(&loaded.program, &mut files);
    report.diagnostics.extend(diagnostics);
    (game, report, loaded.identities)
}

/// Loads, checks and compiles a program to AGI 2 game files, as
/// [`check_program`] does.
///
/// Returns the files, which are `None` if the report contains errors, and
/// the report of all diagnostics.
pub fn compile_program(
    main: load::Main,
    host: &mut dyn load::Host,
    read: &mut ReadResource,
) -> (Option<Vec<agi::OutputFile>>, Report) {
    let (game, mut report, identities) = check_loaded(main, host, read);
    let Some(game) = game else {
        return (None, report);
    };
    let mut resources = SourceFiles {
        files: &report.files,
        identities: &identities,
        host: read,
    };
    let (files, diagnostics) = agi::compile_v2(&game, &mut resources);
    report.diagnostics.extend(diagnostics);
    (files, report)
}

/// Decodes, parses and checks a program of one source file, which cannot
/// import others, reading the resource files it declares with `read`, from
/// the directory of `name`.
pub fn check_source(name: &str, bytes: &[u8], read: &mut ReadResource) -> (Option<Game>, Report) {
    let main = load::Main {
        name,
        identity: PathBuf::from(name),
        bytes,
    };
    check_program(main, &mut NoImports, read)
}

/// A host for a program of one source file.
struct NoImports;

impl load::Host for NoImports {
    fn read_source(&mut self, _: &str) -> io::Result<(PathBuf, Vec<u8>)> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this program cannot import files",
        ))
    }
}

/// Reads a program's source files from the filesystem.
pub struct FsHost {
    /// The directory of the main source file's canonical path.
    dir: PathBuf,
}

impl FsHost {
    /// A host for the main source file at `main`, and the main file's
    /// identity, its canonical path.
    pub fn new(main: &Path) -> io::Result<(FsHost, PathBuf)> {
        let identity = std::fs::canonicalize(main)?;
        let dir = identity.parent().map(Path::to_path_buf).unwrap_or_default();
        Ok((FsHost { dir }, identity))
    }
}

impl load::Host for FsHost {
    /// Reads a file relative to the main file's directory. Every name in a
    /// `use` path is an identifier, so the path cannot leave it, and `/`
    /// is a separator on every supported host.
    fn read_source(&mut self, path: &str) -> io::Result<(PathBuf, Vec<u8>)> {
        let identity = std::fs::canonicalize(self.dir.join(path))?;
        let bytes = std::fs::read(&identity)?;
        Ok((identity, bytes))
    }
}

/// Reads resource files from the directory of the source file that
/// declares them, as the design requires, and lists directories of frames.
///
/// Paths use `/` as the separator, which every supported host accepts. The
/// checker has already rejected paths that are not plain relative paths,
/// including any component that starts like a Windows drive prefix, so
/// joining the path as a whole cannot leave the source's directory prefix.
///
/// At most `limit + 1` bytes of a file are read, so a target can report a
/// file that is too large without reading all of it.
pub fn read_bounded(limit: usize) -> FsResources {
    FsResources { limit }
}

/// Resource files and directories on the filesystem; see [`read_bounded`].
pub struct FsResources {
    limit: usize,
}

impl ResourceHost for FsResources {
    fn read(&mut self, dir: &Path, path: &str) -> io::Result<Vec<u8>> {
        let mut data = Vec::new();
        File::open(dir.join(path))?
            .take(self.limit as u64 + 1)
            .read_to_end(&mut data)?;
        Ok(data)
    }

    /// Lists a directory. What each entry is comes from its metadata,
    /// following symbolic links, and no entry is opened, so a FIFO or a
    /// device is never read.
    fn list(&mut self, dir: &Path, path: &str) -> io::Result<Vec<Entry>> {
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(dir.join(path))? {
            let entry = entry?;
            let kind = match std::fs::metadata(entry.path()) {
                Ok(metadata) if metadata.is_file() => EntryKind::File,
                Ok(metadata) if metadata.is_dir() => EntryKind::Directory,
                Ok(_) => EntryKind::Special,
                Err(_) if entry.file_type()?.is_symlink() => EntryKind::BrokenLink,
                Err(error) => return Err(error),
            };
            entries.push(Entry {
                name: entry.file_name().to_string_lossy().into_owned(),
                kind,
            });
        }
        Ok(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn reads_from_a_directory_and_bounded() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/read-tests");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("game")).unwrap();
        std::fs::create_dir_all(dir.join("art")).unwrap();
        std::fs::write(dir.join("art/p.agp"), b"0123456789").unwrap();
        let mut read = read_bounded(4);
        assert_eq!(
            read.read(&dir.join("game"), "../art/p.agp").unwrap(),
            b"01234"
        );
        let mut read = read_bounded(100);
        assert_eq!(read.read(&dir, "art/p.agp").unwrap(), b"0123456789");
        assert!(read.read(&dir, "game/p.agp").is_err());
    }

    /// A fresh directory for a test, under `target/`.
    fn test_dir(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/host-tests")
            .join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A PNG of one row of `pixels` 8-bit RGBA pixels.
    fn png_row(pixels: &[[u8; 4]]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, pixels.len() as u32, 1);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(pixels.as_flattened()).unwrap();
        writer.finish().unwrap();
        out
    }

    /// Compiles a game, in `dir/game.qv`, whose `ego` has a view built from
    /// the frames in `dir/art/`.
    fn compile_frames(dir: &Path) -> (Option<Vec<agi::OutputFile>>, Report) {
        let source = "object ego { location = r; view = v; x = 0; y = 50; }\n\
                      room r {}\n\
                      view v { directory = \"art/\"; }\n";
        std::fs::write(dir.join("game.qv"), source).unwrap();
        let (mut host, identity) = FsHost::new(&dir.join("game.qv")).unwrap();
        let main = load::Main {
            name: "game.qv",
            identity,
            bytes: source.as_bytes(),
        };
        compile_program(main, &mut host, &mut read_bounded(1 << 20))
    }

    #[cfg(unix)]
    #[test]
    fn lists_entries_by_what_they_are() {
        use std::os::unix::fs::symlink;
        let dir = test_dir("list");
        std::fs::write(dir.join("file"), b"x").unwrap();
        std::fs::create_dir(dir.join("dir")).unwrap();
        symlink(dir.join("file"), dir.join("to-file")).unwrap();
        symlink(dir.join("dir"), dir.join("to-dir")).unwrap();
        symlink(dir.join("missing"), dir.join("broken")).unwrap();
        let fifo = std::process::Command::new("mkfifo")
            .arg(dir.join("fifo"))
            .status()
            .unwrap();
        assert!(fifo.success());
        let mut entries = read_bounded(10).list(&dir, ".").unwrap();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        let found: Vec<_> = entries.iter().map(|e| (e.name.as_str(), e.kind)).collect();
        assert_eq!(
            found,
            [
                ("broken", EntryKind::BrokenLink),
                ("dir", EntryKind::Directory),
                ("fifo", EntryKind::Special),
                ("file", EntryKind::File),
                ("to-dir", EntryKind::Directory),
                ("to-file", EntryKind::File),
            ]
        );
        assert!(read_bounded(10).list(&dir, "file").is_err());
        assert!(read_bounded(10).list(&dir, "missing").is_err());
    }

    #[test]
    fn builds_views_from_frames_on_disk() {
        let dir = test_dir("frames");
        std::fs::create_dir(dir.join("art")).unwrap();
        const WHITE: [u8; 4] = [255, 255, 255, 255];
        std::fs::write(dir.join("art/00-00.png"), png_row(&[WHITE, WHITE])).unwrap();
        std::fs::write(dir.join("art/notes.txt"), b"ignored").unwrap();
        std::fs::create_dir(dir.join("art/old")).unwrap();
        let (files, report) = compile_frames(&dir);
        assert!(report.diagnostics.is_empty(), "{}", report.render());
        let files = files.unwrap();
        // The view is packaged: one loop of one 1 × 1 white cel, with
        // colour 0 transparent.
        let view = [1, 1, 1, 0, 0, 7, 0, 1, 3, 0, 1, 1, 0, 0xF1, 0];
        let volume = &files.iter().find(|f| f.name == "VOL.0").unwrap().data;
        assert!(volume.windows(view.len()).any(|w| w == view));
    }

    #[cfg(unix)]
    #[test]
    fn frames_that_are_not_regular_files_are_never_opened() {
        use std::os::unix::fs::symlink;
        let dir = test_dir("special-frames");
        std::fs::create_dir(dir.join("art")).unwrap();
        const WHITE: [u8; 4] = [255, 255, 255, 255];
        std::fs::write(dir.join("white.png"), png_row(&[WHITE, WHITE])).unwrap();
        // A link to a regular file is a frame.
        symlink(dir.join("white.png"), dir.join("art/00-00.png")).unwrap();
        // A FIFO would block if it were opened for reading.
        let fifo = std::process::Command::new("mkfifo")
            .arg(dir.join("art/00-01.png"))
            .status()
            .unwrap();
        assert!(fifo.success());
        symlink(dir.join("missing.png"), dir.join("art/00-02.png")).unwrap();
        symlink(dir.join("art"), dir.join("art/00-03.png")).unwrap();
        let (files, report) = compile_frames(&dir);
        assert!(files.is_none());
        let messages: Vec<_> = report
            .diagnostics
            .iter()
            .map(|d| d.message.as_str())
            .collect();
        assert_eq!(
            messages,
            [
                "frame `art/00-01.png` is not a regular file",
                "frame `art/00-02.png` is not a regular file",
                "frame `art/00-03.png` is not a regular file",
            ]
        );
    }
}
