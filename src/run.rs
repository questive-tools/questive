//! Playing a compiled game from a temporary directory (`qvc --run`).
//!
//! What belongs to this run goes in one new directory, which is deleted when
//! the runner, the program that plays the game, ends: the game's files, its
//! saves, and the runner's settings, log and screenshots. Nothing is written
//! beside the source, and the player's own settings and saves are not used.
//! The caches that ScummVM shares between all games, such as for icons, stay
//! where it normally has them, and are not deleted.
//!
//! The runner must be the interpreter itself, or become it, as a shell script
//! does with `exec`. An interruption stops only the process started here, not
//! any that it starts.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::agi::OutputFile;
use crate::output::{OutputError, write_files};

/// The exit status after an interruption, as a shell reports Ctrl+C.
const INTERRUPTED_STATUS: u8 = 130;

/// How often to look whether the runner has ended or `qvc` was interrupted.
const POLL: Duration = Duration::from_millis(50);

/// How long an interrupted runner has to end by itself: Ctrl+C reaches it
/// too, as it runs in the same terminal.
const GRACE: Duration = Duration::from_secs(2);

/// Set when `qvc` is asked to stop.
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// How to play the game.
#[derive(Debug, Default)]
pub struct Options {
    /// Play in a window rather than full screen.
    pub windowed: bool,
    /// The program to run instead of `scummvm`.
    pub runner_path: Option<PathBuf>,
}

/// Why the game could not be played.
#[derive(Debug)]
pub enum RunError {
    /// Interruptions could not be handled, so the directory might be left.
    Handler(ctrlc::Error),
    /// The temporary directory could not be made.
    Directory(io::Error),
    /// The game could not be written in it.
    Output(OutputError),
    /// The runner could not be started, or waited for.
    Runner { program: PathBuf, error: io::Error },
}

/// How a game that was played ended.
#[derive(Debug)]
pub struct Played {
    /// The status for `qvc` to exit with: the runner's own, if it has one.
    pub status: u8,
    /// What to tell the user if the runner failed.
    pub failure: Option<String>,
}

/// How [`run`] ended.
#[derive(Debug)]
pub struct Ended {
    pub result: Result<Played, RunError>,
    /// The temporary directory, if it could not be deleted, and why. This can
    /// happen whether or not the game was played.
    pub left: Option<(PathBuf, io::Error)>,
}

/// Plays the game in `files`, and returns when the runner has ended and the
/// temporary directory is gone. To be called once in a process.
pub fn run(files: &[OutputFile], options: &Options) -> Ended {
    match prepare() {
        Ok(dir) => play_in(dir, |dir| play(files, options, dir)),
        Err(error) => Ended {
            result: Err(error),
            left: None,
        },
    }
}

/// Makes the temporary directory, once an interruption cannot leave it.
fn prepare() -> Result<tempfile::TempDir, RunError> {
    ctrlc::set_handler(|| INTERRUPTED.store(true, Ordering::SeqCst)).map_err(RunError::Handler)?;
    let mut builder = tempfile::Builder::new();
    builder.prefix("qvc-run-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    builder.tempdir().map_err(RunError::Directory)
}

/// Runs `play` with the temporary directory, then deletes that, whatever the
/// result.
fn play_in(
    dir: tempfile::TempDir,
    play: impl FnOnce(&Path) -> Result<Option<ExitStatus>, RunError>,
) -> Ended {
    let result = play(dir.path()).map(played);
    Ended {
        result,
        left: delete(dir),
    }
}

/// What the runner's status, or `None` for an interruption, means for `qvc`.
fn played(status: Option<ExitStatus>) -> Played {
    let (status, failure) = match status {
        None => (INTERRUPTED_STATUS, None),
        Some(status) if status.success() => (0, None),
        // A runner ended by a signal has no status of its own.
        Some(status) => (
            status
                .code()
                .and_then(|code| u8::try_from(code).ok())
                .filter(|&code| code != 0)
                .unwrap_or(1),
            Some(status.to_string()),
        ),
    };
    Played { status, failure }
}

/// The program that plays the game.
pub fn program(options: &Options) -> &Path {
    options
        .runner_path
        .as_deref()
        .unwrap_or(Path::new("scummvm"))
}

/// Writes the game in `dir` and plays it. Returns the runner's status, or
/// `None` if `qvc` was interrupted.
fn play(
    files: &[OutputFile],
    options: &Options,
    dir: &Path,
) -> Result<Option<ExitStatus>, RunError> {
    let game = dir.join("game");
    write_files(&game, files, false).map_err(RunError::Output)?;
    let saves = dir.join("saves");
    std::fs::create_dir(&saves).map_err(RunError::Directory)?;
    if INTERRUPTED.load(Ordering::SeqCst) {
        return Ok(None);
    }
    let program = program(options);
    let failed = |error| RunError::Runner {
        program: program.to_path_buf(),
        error,
    };
    let mut child = Command::new(program)
        .args(scummvm_arguments(dir, &game, &saves, options.windowed))
        .spawn()
        .map_err(failed)?;
    let ended = wait(&mut child);
    if ended.is_err() {
        // Do not leave it running without its files.
        let _ = child.kill();
        let _ = child.wait();
    }
    ended.map_err(failed)
}

/// The arguments with which ScummVM plays `game`, keeping what it writes in
/// `dir`.
fn scummvm_arguments(dir: &Path, game: &Path, saves: &Path, windowed: bool) -> Vec<OsString> {
    let with = |option: &str, path: &Path| {
        let mut argument = OsString::from(option);
        argument.push(path);
        argument
    };
    vec![
        with("--config=", &dir.join("scummvm.ini")),
        with("--logfile=", &dir.join("scummvm.log")),
        with("--savepath=", saves),
        with("--screenshotpath=", dir),
        if windowed {
            "--no-fullscreen".into()
        } else {
            "--fullscreen".into()
        },
        with("--path=", game),
        "--auto-detect".into(),
    ]
}

/// Waits for the runner to end. If `qvc` is interrupted, stops the runner,
/// unless it ends by itself, and returns `None`.
fn wait(child: &mut Child) -> io::Result<Option<ExitStatus>> {
    let mut deadline = None;
    loop {
        let ended = child.try_wait()?;
        if INTERRUPTED.load(Ordering::SeqCst) {
            if ended.is_some() {
                return Ok(None);
            }
            if Instant::now() >= *deadline.get_or_insert_with(|| Instant::now() + GRACE) {
                child.kill()?;
                child.wait()?;
                return Ok(None);
            }
        } else if ended.is_some() {
            return Ok(ended);
        }
        std::thread::sleep(POLL);
    }
}

/// Deletes the temporary directory. Windows can keep a file in use for a
/// moment after the program that had it open has ended, so this tries for a
/// second. Returns the directory and the error if it is still there.
fn delete(dir: tempfile::TempDir) -> Option<(PathBuf, io::Error)> {
    // Dropping it would try once more, and hide the error.
    let path = dir.keep();
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match std::fs::remove_dir_all(&path) {
            Ok(()) => return None,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            Err(error) if Instant::now() >= deadline => return Some((path, error)),
            Err(_) => std::thread::sleep(POLL),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn set_mode(path: &Path, mode: u32) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// Makes a directory in `dir` whose file only a privileged user, such as
    /// root, can delete.
    fn lock(dir: &Path) {
        let locked = dir.join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::write(locked.join("file"), "").unwrap();
        set_mode(&locked, 0o500);
    }

    /// Deletes a directory with a locked one in it.
    fn unlock_and_delete(dir: &Path) {
        set_mode(&dir.join("locked"), 0o700);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Whether [`lock`] keeps this user from deleting a directory, found
    /// without the code under test.
    fn locking_works() -> bool {
        let dir = tempfile::tempdir().unwrap().keep();
        lock(&dir);
        let prevented = std::fs::remove_dir_all(&dir).is_err();
        if prevented {
            unlock_and_delete(&dir);
        }
        prevented
    }

    /// Ends a run with `result` and a directory that cannot be deleted, which
    /// must be reported, and returns the result.
    fn undeletable(result: Result<Option<ExitStatus>, RunError>) -> Result<Played, RunError> {
        let mut made = PathBuf::new();
        let ended = play_in(tempfile::tempdir().unwrap(), |dir| {
            made = dir.to_path_buf();
            lock(dir);
            result
        });
        assert!(made.exists());
        unlock_and_delete(&made);
        let (path, _) = ended.left.expect("the directory that is left");
        assert_eq!(path, made);
        ended.result
    }

    #[test]
    fn a_directory_that_is_left_is_reported_with_the_result() {
        if !locking_works() {
            eprintln!("skipped: this user can delete anything");
            return;
        }
        // The game was played.
        let played = undeletable(Ok(Some(ExitStatus::default())));
        assert_eq!(played.unwrap().status, 0);
        // It could not be, and that error is kept.
        let error = RunError::Runner {
            program: "scummvm".into(),
            error: io::ErrorKind::NotFound.into(),
        };
        let result = undeletable(Err(error));
        assert!(matches!(result, Err(RunError::Runner { .. })));
    }

    #[test]
    fn the_directory_is_deleted_after_an_error() {
        let mut made = PathBuf::new();
        let ended = play_in(tempfile::tempdir().unwrap(), |dir| {
            made = dir.to_path_buf();
            std::fs::write(dir.join("file"), "").unwrap();
            Err(RunError::Directory(io::ErrorKind::StorageFull.into()))
        });
        assert!(ended.left.is_none());
        assert!(ended.result.is_err());
        assert!(!made.exists());
    }
}
