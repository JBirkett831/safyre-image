//! Text layers.

use serde::{Deserialize, Serialize};

/// What a text layer says and how.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TextSpec {
    pub text: String,
    pub family: String,
    /// Pixels.
    pub size: f32,
    pub colour: [u8; 4],
    pub bold: bool,
    pub italic: bool,
}
