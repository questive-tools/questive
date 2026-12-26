//! The AGI backend.
//!
//! Imported picture and view files are validated first ([`picture`],
//! [`view`]), with the checks they share in this module. Lowering
//! ([`lower`]) turns the engine-independent [`Game`] into AGI logic
//! resources, applying AGI's limits and text encoding, and numbers the
//! pictures and views. Serialization ([`v2`]) writes those resources as AGI 2 game
//! files. See `docs/agi-backend.md`.

mod code;
mod contact;
pub mod logic;
pub mod lower;
mod patrol;
pub mod picture;
mod play;
#[cfg(test)]
pub(crate) mod sim;
pub mod v2;
mod verbs;
pub mod view;
mod walk;

use crate::check::Files;
use crate::diagnostic::Diagnostic;
use crate::game::{Game, Resource};

/// The largest resource a `VOL` header's 16-bit length can describe.
/// Imported files are read only up to just past this size.
pub const MAX_RESOURCE_LEN: usize = 0xFFFF;

/// A problem found at a byte offset in an imported resource file.
#[derive(Debug, PartialEq, Eq)]
pub struct Invalid {
    pub offset: usize,
    pub message: String,
}

impl Invalid {
    fn new(offset: usize, message: impl Into<String>) -> Self {
        Invalid {
            offset,
            message: message.into(),
        }
    }
}

/// Checks an imported resource file of the kind named by `noun`, reporting
/// problems at the file's path. `validate` checks the native format;
/// `other_format` identifies a related format once validation has failed.
///
/// The size is checked first, so that a large file is never scanned. The
/// file may have been read only up to just past [`MAX_RESOURCE_LEN`].
fn check_import(
    resource: &Resource,
    noun: &str,
    validate: fn(&[u8]) -> Result<(), Invalid>,
    other_format: fn(&[u8]) -> Option<String>,
) -> Result<(), Diagnostic> {
    if resource.data.len() > MAX_RESOURCE_LEN {
        return Err(Diagnostic::error(format!(
            "`{}` is too large for an AGI {noun}",
            resource.path
        ))
        .with_span(resource.path_span)
        .with_note(format!(
            "the file is larger than {MAX_RESOURCE_LEN} bytes, the largest AGI resource"
        )));
    }
    let Err(error) = validate(&resource.data) else {
        return Ok(());
    };
    let mut diagnostic =
        Diagnostic::error(format!("`{}` is not a valid AGI {noun}", resource.path))
            .with_span(resource.path_span)
            .with_note(format!(
                "at byte offset {} (0x{:X}): {}",
                error.offset, error.offset, error.message
            ));
    if let Some(format) = other_format(&resource.data) {
        diagnostic = diagnostic.with_note(format);
    }
    Err(diagnostic)
}

/// Whether a file starts with a 5-byte AGI 2 `VOL` resource header whose
/// length matches the rest of the file, as AGDS writes.
fn vol_header(data: &[u8]) -> bool {
    matches!(data, [0x12, 0x34, _, low, high, rest @ ..]
        if usize::from(u16::from_le_bytes([*low, *high])) == rest.len())
}

/// A generated game file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputFile {
    pub name: &'static str,
    pub data: Vec<u8>,
}

impl OutputFile {
    fn new(name: &'static str, data: Vec<u8>) -> Self {
        OutputFile { name, data }
    }
}

/// Compiles a game to AGI 2 files, reading the frames of views declared
/// with `directory` with `files`. The files are `None` if any diagnostic is
/// an error; warnings do not prevent them.
pub fn compile_v2(
    game: &Game,
    files: &mut dyn Files,
) -> (Option<Vec<OutputFile>>, Vec<Diagnostic>) {
    // Unused resources are validated too, though they are not packaged.
    let mut diagnostics: Vec<Diagnostic> = game
        .pictures
        .iter()
        .filter_map(|picture| picture::check(picture).err())
        .collect();
    // Views built from frames are encoded into a copy of the game, then
    // checked like any other.
    let built = game
        .views
        .iter()
        .any(|view| view.frames.is_some())
        .then(|| {
            let mut game = game.clone();
            for view in &mut game.views {
                let Some(frames) = view.frames.take() else {
                    continue;
                };
                let (data, found) = view::frames::build(view, &frames, files);
                view.data = data.unwrap_or_default();
                diagnostics.extend(found);
                view.frames = Some(frames);
            }
            game
        });
    let game = built.as_ref().unwrap_or(game);
    let views: Vec<Option<view::Checked>> = game
        .views
        .iter()
        .map(|view| {
            if view.frames.is_some() && view.data.is_empty() {
                // Its frames have been reported.
                return None;
            }
            match view::check(view) {
                Ok(checked) => Some(checked),
                Err(diagnostic) => {
                    diagnostics.push(diagnostic);
                    None
                }
            }
        })
        .collect();
    let resources = match lower::lower(game, &views) {
        // Normalized frames give warnings, which do not stop the game.
        Ok(resources) if !diagnostics.iter().any(Diagnostic::is_error) => Some(resources),
        Ok(_) => None,
        Err(errors) => {
            diagnostics.extend(errors);
            None
        }
    };
    diagnostics.extend(lower::warnings(game, &views));
    let Some(resources) = resources else {
        return (None, diagnostics);
    };
    match v2::files(&resources) {
        Ok(files) => (Some(files), diagnostics),
        Err(v2::TooLarge) => {
            diagnostics.push(
                Diagnostic::error("the game is too large for one AGI volume file")
                    .with_note("splitting game data across volumes is not supported yet"),
            );
            (None, diagnostics)
        }
    }
}
