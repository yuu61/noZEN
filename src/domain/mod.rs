//! IME の状態と「全角英数を半角英数に戻す」ルール。OS には依存しない。

mod detector;
mod ime_state;

pub use detector::{FullwidthDetector, REQUIRED_STREAK, Verdict};
pub use ime_state::{ConversionMode, ImeState, ImeWrite};
