//! The AGI backend.
//!
//! Imported picture files are validated first ([`picture`]). Lowering
//! ([`lower`]) turns the engine-independent [`Game`] into AGI logic
//! resources, applying AGI's limits and text encoding, and numbers the
//! pictures. Serialization ([`v2`]) writes those resources as AGI 2 game
//! files. See `docs/agi-backend.md`.

pub mod logic;
pub mod lower;
pub mod picture;
pub mod v2;

use crate::diagnostic::Diagnostic;
use crate::game::Game;

/// The largest resource a `VOL` header's 16-bit length can describe.
/// Imported files are read only up to just past this size.
pub const MAX_RESOURCE_LEN: usize = 0xFFFF;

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

/// Compiles a game to AGI 2 files.
pub fn compile_v2(game: &Game) -> Result<Vec<OutputFile>, Vec<Diagnostic>> {
    // Unused pictures are validated too, though they are not packaged.
    let mut diagnostics: Vec<Diagnostic> = game
        .pictures
        .iter()
        .filter_map(|picture| picture::check(picture).err())
        .collect();
    let resources = match lower::lower(game) {
        Ok(resources) if diagnostics.is_empty() => resources,
        Ok(_) => return Err(diagnostics),
        Err(errors) => {
            diagnostics.extend(errors);
            return Err(diagnostics);
        }
    };
    v2::files(&resources).map_err(|v2::TooLarge| {
        vec![
            Diagnostic::error("the game is too large for one AGI volume file")
                .with_note("splitting game data across volumes is not supported yet"),
        ]
    })
}
