//! 入力モードが全角英数になったら半角英数に戻す。

pub mod application;
pub mod domain;
pub mod infrastructure;
pub mod presentation;
mod win32;

/// アプリの名前。ダイアログの題名と、多重起動防止のミューテックス名に使う。
pub const APP_NAME: &str = "noZEN";
