//! ユースケース。IME の読み書きは `ImeGateway` 越しに行う。

mod ports;
mod revert_fullwidth;

pub use ports::ImeGateway;
pub use revert_fullwidth::{Outcome, RevertFullwidthAlnum};
