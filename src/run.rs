//! Playing a compiled game from a temporary directory (`qvc --run`).
//!
//! What belongs to this run goes in one new directory, which is deleted when
//! the runner, the program that plays the game, ends: the game's files, its
//! saves, and the runner's settings, log and screenshots. Nothing is written
//! beside the source, and the player's own settings and saves are not used.
//! Caches shared with other programs, such as ScummVM's for icons, stay where
//! they normally are, and are not deleted.
//!
//! The runner must be the emulator itself, or become it, as a shell script
//! does with `exec`. An interruption stops only the process started here, not
//! any that it starts.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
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

/// The files of Sierra's AGI 2 interpreter that are needed to run a game.
const REQUIRED_FILES: [&str; 3] = ["SIERRA.COM", "AGI", "AGIDATA.OVL"];

/// Its files for particular graphics hardware, which not every version has.
const GRAPHICS_FILES: [&str; 8] = [
    "CGA_GRAF.OVL",
    "EGA_GRAF.OVL",
    "HGC_FONT",
    "HGC_GRAF.OVL",
    "HGC_OBJS.OVL",
    "IBM_OBJS.OVL",
    "JR_GRAF.OVL",
    "VG_GRAF.OVL",
];

/// The batch file that runs agi16, in the game's directory.
const AGI16_BATCH: &str = "PLAY.BAT";

/// Where it puts what agi16 prints, and how agi16 ended: [`AGI16_RUNNING`],
/// then its exit status, also if that is 0. DOSBox-X ends when agi16 does, so
/// they would not be seen on its screen, and its own status does not tell.
const AGI16_OUTPUT: &str = "AGI16.OUT";
const AGI16_RESULT: &str = "AGI16.RES";

/// The result until agi16 ends.
const AGI16_RUNNING: &str = "running";

/// The statuses that agi16 has for failures.
const AGI16_FAILURES: std::ops::RangeInclusive<u8> = 1..=4;

/// The runners, as `--runner` and `qv.toml` name them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum RunnerName {
    /// ScummVM
    Scummvm,
    /// Sierra's own interpreter, in DOSBox-X
    Sierra,
    /// The agi16 interpreter, in DOSBox-X
    Agi16,
}

impl RunnerName {
    /// The name to give for it.
    pub fn name(self) -> &'static str {
        match self {
            RunnerName::Scummvm => "scummvm",
            RunnerName::Sierra => "sierra",
            RunnerName::Agi16 => "agi16",
        }
    }
}

/// What plays the game.
#[derive(Debug)]
pub enum Runner {
    /// ScummVM, with its own interpreter.
    ScummVm,
    /// Sierra's interpreter, from the directory `interpreter`, in DOSBox-X.
    Sierra { interpreter: PathBuf },
    /// agi16, whose program is the file `interpreter`, in DOSBox-X.
    Agi16 { interpreter: PathBuf },
}

impl Runner {
    /// The program to run, looked for on the `PATH`.
    fn program(&self) -> &'static str {
        match self {
            Runner::ScummVm => "scummvm",
            Runner::Sierra { .. } | Runner::Agi16 { .. } => "dosbox-x",
        }
    }

    /// What to call that program.
    pub fn name(&self) -> &'static str {
        match self {
            Runner::ScummVm => "ScummVM",
            Runner::Sierra { .. } | Runner::Agi16 { .. } => "DOSBox-X",
        }
    }
}

/// How to play the game.
#[derive(Debug)]
pub struct Options {
    pub runner: Runner,
    /// Play in a window rather than full screen.
    pub windowed: bool,
    /// The program to run instead of the runner's usual one.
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
    /// The interpreter's directory, or a file in it, could not be read.
    Interpreter { path: PathBuf, error: io::Error },
    /// The interpreter's directory does not have these files.
    NotAnInterpreter {
        path: PathBuf,
        missing: Vec<&'static str>,
    },
    /// The interpreter's directory has files whose names are one name to DOS.
    AmbiguousInterpreter { path: PathBuf, names: Vec<String> },
    /// The file given as agi16 is not a DOS program, but this.
    NotAProgram { path: PathBuf, is: &'static str },
    /// The runner could not be started, or waited for.
    Runner { program: PathBuf, error: io::Error },
}

/// How a game that was played ended.
#[derive(Debug)]
pub struct Played {
    /// The status for `qvc` to exit with: the runner's own, if it has one.
    pub status: u8,
    /// What to tell the user if the game could not be played to its end.
    pub failure: Option<Failure>,
}

/// How the runner, or the interpreter it ran, failed.
#[derive(Debug)]
pub struct Failure {
    /// Which program failed.
    pub program: String,
    /// Its exit status, or what else went wrong, in words.
    pub reason: String,
    /// What it printed, if that was not shown.
    pub log: String,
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
    let prepared = interpreter_files(&options.runner).and_then(|more| Ok((more, prepare()?)));
    match prepared {
        Ok((more, dir)) => play_in(dir, |dir| play(files, &more, options, dir)),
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
fn play_in(dir: tempfile::TempDir, play: impl FnOnce(&Path) -> Result<Played, RunError>) -> Ended {
    let result = play(dir.path());
    Ended {
        result,
        left: delete(dir),
    }
}

/// The text of a file that a runner wrote, to show, or nothing.
fn printed(path: &Path) -> String {
    let text = std::fs::read(path).unwrap_or_default();
    String::from_utf8_lossy(&text).into_owned()
}

/// What the status of the runner, or `None` for an interruption, means for
/// `qvc`. `dir` still has the files it wrote.
fn played(status: Option<ExitStatus>, options: &Options, dir: &Path) -> Played {
    let Some(status) = status else {
        return Played {
            status: INTERRUPTED_STATUS,
            failure: None,
        };
    };
    if !status.success() {
        // A runner ended by a signal has no status of its own.
        let code = status.code().and_then(|code| u8::try_from(code).ok());
        return Played {
            status: code.filter(|&code| code != 0).unwrap_or(1),
            failure: Some(Failure {
                program: program(options).display().to_string(),
                reason: status.to_string(),
                log: printed(&dir.join(LOG)),
            }),
        };
    }
    match options.runner {
        Runner::Agi16 { .. } => agi16_played(dir),
        Runner::ScummVm | Runner::Sierra { .. } => Played {
            status: 0,
            failure: None,
        },
    }
}

/// How agi16 ended, when DOSBox-X itself ended well.
fn agi16_played(dir: &Path) -> Played {
    let game = dir.join("game");
    let failed = |status, reason, log: &Path| Played {
        status,
        failure: Some(Failure {
            program: "agi16".to_string(),
            reason,
            log: printed(log),
        }),
    };
    let result = match std::fs::read(game.join(AGI16_RESULT)) {
        Ok(result) => String::from_utf8_lossy(&result).into_owned(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let reason = "DOSBox-X ended without starting it".to_string();
            return failed(1, reason, &dir.join(LOG));
        }
        Err(error) => {
            let reason = format!("cannot read its result: {error}");
            return failed(1, reason, &game.join(AGI16_OUTPUT));
        }
    };
    let result = result.trim();
    match result.parse() {
        Ok(status) if AGI16_FAILURES.contains(&status) => {
            let reason = format!("exit status: {status}");
            failed(status, reason, &game.join(AGI16_OUTPUT))
        }
        // Closing DOSBox-X's window while the game runs is a way to stop
        // playing, as it is with the other runners.
        _ if result == "0" || result == AGI16_RUNNING => Played {
            status: 0,
            failure: None,
        },
        _ => {
            let reason = format!("its result is not an exit status it has: {result:?}");
            failed(1, reason, &game.join(AGI16_OUTPUT))
        }
    }
}

fn cannot_read(path: &Path, error: io::Error) -> RunError {
    RunError::Interpreter {
        path: path.to_path_buf(),
        error,
    }
}

/// The interpreter's files to put with the game, with their names.
fn interpreter_files(runner: &Runner) -> Result<Vec<OutputFile>, RunError> {
    match runner {
        Runner::ScummVm => Ok(Vec::new()),
        Runner::Sierra { interpreter } => sierra_files(interpreter),
        Runner::Agi16 { interpreter } => agi16_files(interpreter),
    }
}

/// What `data` is, if it is not a whole DOS program in the EXE format. DOS
/// checks little of this, and can hang instead of failing.
fn not_a_dos_program(data: &[u8]) -> Option<&'static str> {
    const DAMAGED: Option<&str> = Some("a damaged or incomplete DOS program");
    let word = |at: usize| {
        Some(usize::from(u16::from_le_bytes([
            *data.get(at)?,
            *data.get(at + 1)?,
        ])))
    };
    if !data.starts_with(b"MZ") {
        return Some("not a DOS program");
    }
    // The header's fixed part, which ends with where the relocations are.
    let (Some(last_page), Some(pages), Some(relocations), Some(paragraphs), Some(table)) =
        (word(2), word(4), word(6), word(8), word(24))
    else {
        return DAMAGED;
    };
    // A newer format's own header, where the DOS one says it is. Windows
    // programs start with a small DOS program, which only prints a message.
    if let (Some(low), Some(high)) = (word(60), word(62)) {
        let new = data.get(low | high << 16..).unwrap_or_default();
        // Two letters could be there by chance, if this is no such header.
        if new.starts_with(b"PE\0\0") || (table >= 64 && new.starts_with(b"NE")) {
            return Some("a Windows program, not a DOS one");
        }
    }
    // Its size is in pages of 512 bytes, with the bytes used of the last one,
    // or 0 if that is full.
    let size = match last_page {
        0 => pages * 512,
        1..512 if pages > 0 => (pages - 1) * 512 + last_page,
        _ => return DAMAGED,
    };
    let header = paragraphs * 16;
    let whole = size <= data.len() && header >= 28 && header < size;
    let relocated = relocations == 0 || table + relocations * 4 <= header;
    if whole && relocated { None } else { DAMAGED }
}

/// agi16's program, and a batch file to run it.
fn agi16_files(program: &Path) -> Result<Vec<OutputFile>, RunError> {
    let data = std::fs::read(program).map_err(|e| cannot_read(program, e))?;
    if let Some(is) = not_a_dos_program(&data) {
        return Err(RunError::NotAProgram {
            path: program.to_path_buf(),
            is,
        });
    }
    let mut batch = format!(
        "@echo off\necho {AGI16_RUNNING} > {AGI16_RESULT}\nAGI16 /errout > {AGI16_OUTPUT}\n"
    );
    // `if errorlevel` is true for any status from that one up.
    for status in AGI16_FAILURES.rev() {
        batch += &format!("if errorlevel {status} goto s{status}\n");
    }
    batch += &format!("echo 0 > {AGI16_RESULT}\ngoto end\n");
    for status in AGI16_FAILURES {
        batch += &format!(":s{status}\necho {status} > {AGI16_RESULT}\ngoto end\n");
    }
    batch += ":end\n";
    Ok(vec![
        OutputFile {
            name: "AGI16.EXE",
            data,
        },
        OutputFile {
            name: AGI16_BATCH,
            data: batch.replace('\n', "\r\n").into_bytes(),
        },
    ])
}

/// The files of Sierra's interpreter. Only those are read from its directory,
/// which can hold a whole game. DOS ignores the case of names, so this does
/// too.
fn sierra_files(interpreter: &Path) -> Result<Vec<OutputFile>, RunError> {
    let mut files: Vec<OutputFile> = Vec::new();
    let mut names = Vec::new();
    let mut missing = REQUIRED_FILES.to_vec();
    let entries = std::fs::read_dir(interpreter).map_err(|e| cannot_read(interpreter, e))?;
    for entry in entries {
        let entry = entry.map_err(|e| cannot_read(interpreter, e))?;
        let name = entry.file_name();
        let mut wanted = REQUIRED_FILES.iter().chain(&GRAPHICS_FILES);
        let Some(&known) = wanted.find(|known| name.eq_ignore_ascii_case(known)) else {
            continue;
        };
        let path = entry.path();
        let bytes = std::fs::read(&path).map_err(|e| cannot_read(&path, e))?;
        missing.retain(|&file| file != known);
        names.push((known, name.to_string_lossy().into_owned()));
        files.push(OutputFile {
            name: known,
            data: bytes,
        });
    }
    // Which of `AGI` and `agi` is meant cannot be known, and a wrong guess
    // could mix two versions of the interpreter.
    names.sort();
    let same = |(known, _): &(&str, String)| names.iter().filter(|(k, _)| k == known).count() > 1;
    let ambiguous: Vec<_> = names.iter().filter(|name| same(name)).collect();
    if !ambiguous.is_empty() {
        return Err(RunError::AmbiguousInterpreter {
            path: interpreter.to_path_buf(),
            names: ambiguous
                .into_iter()
                .map(|(_, name)| name.clone())
                .collect(),
        });
    }
    if missing.is_empty() {
        Ok(files)
    } else {
        Err(RunError::NotAnInterpreter {
            path: interpreter.to_path_buf(),
            missing,
        })
    }
}

/// The program that plays the game.
pub fn program(options: &Options) -> &Path {
    options
        .runner_path
        .as_deref()
        .unwrap_or(Path::new(options.runner.program()))
}

/// Writes the game in `dir`, with the interpreter's files, and plays it.
fn play(
    files: &[OutputFile],
    interpreter: &[OutputFile],
    options: &Options,
    dir: &Path,
) -> Result<Played, RunError> {
    let game = dir.join("game");
    write_files(&game, files, false).map_err(RunError::Output)?;
    write_files(&game, interpreter, false).map_err(RunError::Output)?;
    let saves = dir.join("saves");
    std::fs::create_dir(&saves).map_err(RunError::Directory)?;
    let program = program(options);
    if INTERRUPTED.load(Ordering::SeqCst) {
        return Ok(played(None, options, dir));
    }
    let failed = |error| RunError::Runner {
        program: program.to_path_buf(),
        error,
    };
    let mut command = match options.runner {
        Runner::ScummVm => {
            let mut command = Command::new(program);
            command.args(scummvm_arguments(dir, &game, &saves, options.windowed));
            command
        }
        Runner::Sierra { .. } => {
            dosbox(program, dir, options.windowed, "SIERRA").map_err(failed)?
        }
        Runner::Agi16 { .. } => {
            let start = format!("call {AGI16_BATCH}");
            dosbox(program, dir, options.windowed, &start).map_err(failed)?
        }
    };
    let mut child = command.spawn().map_err(failed)?;
    let ended = wait(&mut child);
    if ended.is_err() {
        // Do not leave it running without its files.
        let _ = child.kill();
        let _ = child.wait();
    }
    let status = ended.map_err(failed)?;
    Ok(played(status, options, dir))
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

/// The file in the temporary directory for what DOSBox-X prints, which is a
/// hundred lines even when all is well.
const LOG: &str = "dosbox-x.log";

/// The command with which DOSBox-X plays the game in `dir`, with the DOS
/// command `start`, and ends when that does.
///
/// It runs in `dir` and mounts the game's directory by its relative name.
/// `mount` is a DOS command line, in which a path could not be quoted safely.
fn dosbox(program: &Path, dir: &Path, windowed: bool, start: &str) -> io::Result<Command> {
    let mut command = command_from_here(program)?;
    // DOSBox-X takes settings from these, even with `-defaultconf`. They could
    // put files outside `dir`, or change the machine.
    for (name, _) in std::env::vars_os() {
        let bytes = name.as_encoded_bytes();
        if bytes.len() >= 7 && bytes[..7].eq_ignore_ascii_case(b"DOSBOX_") {
            command.env_remove(name);
        }
    }
    let log = std::fs::File::create(dir.join(LOG))?;
    command.stderr(log.try_clone()?).stdout(log);
    command.stdin(Stdio::null()).current_dir(dir);
    // Not the user's own settings and key mappings.
    command.args(["-defaultconf", "-defaultmapper"]);
    command.args(["-fastlaunch", "-nomenu", "-nopromptfolder"]);
    command.arg("-defaultdir").arg(dir);
    // For the emulator's own save states.
    command.arg("-savedir").arg(dir.join("saves"));
    if !windowed {
        command.arg("-fullscreen");
    }
    for setting in [
        "dosbox machine=ega",
        "dosbox quit warning=false",
        "render aspect=true",
    ] {
        command.args(["-set", setting]);
    }
    for line in ["mount c game", "c:", start, "exit"] {
        command.args(["-c", line]);
    }
    Ok(command)
}

/// A command for `program` that can run in another directory. A relative path
/// to it, or a relative directory on the `PATH`, is still relative to the one
/// `qvc` runs in.
fn command_from_here(program: &Path) -> io::Result<Command> {
    if program.components().count() > 1 {
        return Ok(Command::new(std::path::absolute(program)?));
    }
    #[cfg_attr(not(unix), expect(unused_mut))]
    let mut command = Command::new(program);
    // The system looks for the program, after changing directory, so give it
    // a `PATH` that means the same there. Windows looks before that.
    #[cfg(unix)]
    if let Some(path) = std::env::var_os("PATH") {
        let here = std::env::current_dir()?;
        let dirs = std::env::split_paths(&path)
            // An empty entry is the current directory, as joining it gives.
            .map(|dir| here.join(dir))
            // A directory with a colon in its name cannot be on a `PATH`.
            .filter(|dir| std::env::join_paths([dir]).is_ok());
        let path = std::env::join_paths(dirs).map_err(io::Error::other)?;
        command.env("PATH", path);
    }
    Ok(command)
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
    fn undeletable(result: Result<Played, RunError>) -> Result<Played, RunError> {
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
        let played = undeletable(Ok(Played {
            status: 3,
            failure: None,
        }));
        assert_eq!(played.unwrap().status, 3);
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
