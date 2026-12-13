//! IME の状態と入力モード、「入力モードが切り替わった」の判定。OS には依存しない。

mod detector;
mod ime_state;

pub use detector::ModeSwitchDetector;
pub use ime_state::{ConversionMode, ImeState, InputMode};
