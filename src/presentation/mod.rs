//! 常駐とタスクトレイの UI。

mod dialog;
mod icon;
mod tray;

pub use dialog::{show_already_running, show_error};
pub use tray::run;
