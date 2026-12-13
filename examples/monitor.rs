//! 前面ウィンドウの IME 状態が変わるたびに表示する。読み取るだけで何も書き換えない。
//! IME ごとの値の確認や、noZEN が効かないときの調査に使う。
//!
//! 使い方: cargo run --example monitor   （Ctrl+C で終了）
#![expect(
    clippy::print_stdout,
    reason = "標準出力に表示するのがこのツールの役目"
)]

use core::time::Duration;
use std::thread;

use nozen::application::ImeGateway as _;
use nozen::infrastructure::Win32ImeGateway;

fn main() -> ! {
    let gateway = Win32ImeGateway;
    let mut last = None;
    loop {
        let snapshot = gateway
            .focused_target()
            .map(|target| (target, gateway.read(target)));
        if snapshot != last {
            match snapshot {
                Some((target, Some(state))) => println!(
                    "IME ウィンドウ {:#x} open={} conversion={:#04x}{}",
                    target.hwnd().addr(),
                    state.open,
                    state.conversion.0,
                    if state.is_fullwidth_alnum() {
                        "  <- 全角英数"
                    } else {
                        ""
                    }
                ),
                Some((target, None)) => {
                    println!("IME ウィンドウ {:#x} 状態を読めない", target.hwnd().addr());
                }
                None => println!("IME ウィンドウなし"),
            }
            last = snapshot;
        }
        thread::sleep(Duration::from_millis(50));
    }
}
