#![windows_subsystem = "windows"]

use nozen::APP_NAME;
use nozen::application::RevertFullwidthAlnum;
use nozen::infrastructure::{SingleInstance, Win32ImeGateway};
use nozen::presentation;

/// IME の状態を確認する間隔
const POLL_INTERVAL_MS: u32 = 50;

fn main() {
    let Some(_instance) = SingleInstance::acquire(APP_NAME) else {
        presentation::show_already_running();
        return;
    };

    let mut use_case = RevertFullwidthAlnum::new(Win32ImeGateway);
    if let Err(error) = presentation::run(POLL_INTERVAL_MS, move || {
        use_case.tick();
    }) {
        presentation::show_error(&format!("起動できませんでした: {error}"));
    }
}
