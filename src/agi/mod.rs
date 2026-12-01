//! The AGI backend.
//!
//! Lowering ([`lower`]) turns the engine-independent [`Game`] into AGI logic
//! resources, applying AGI's limits and text encoding. Serialization
//! ([`v2`]) writes those resources as AGI 2 game files. See
//! `docs/agi-backend.md`.

pub mod logic;
pub mod lower;
pub mod v2;

use crate::diagnostic::Diagnostic;
use crate::game::Game;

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
    let logics = lower::lower(game)?;
    v2::files(&logics).map_err(|v2::TooLarge| {
        vec![
            Diagnostic::error("the game is too large for one AGI volume file")
                .with_note("splitting game data across volumes is not supported yet"),
        ]
    })
}
