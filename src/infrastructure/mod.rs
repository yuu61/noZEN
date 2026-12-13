//! Win32 を使った実装。

mod single_instance;
mod win32_ime;

pub use single_instance::SingleInstance;
pub use win32_ime::{ImeWindow, Win32ImeGateway};
