//! 利用者への知らせ（メッセージボックス）。

use core::ptr::null_mut;

use windows_sys::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MESSAGEBOX_STYLE, MessageBoxW,
};

use crate::APP_NAME;
use crate::win32::wide;

/// 持ち主のないメッセージボックスを出し、閉じられるまで待つ。
fn message_box(text: &str, style: MESSAGEBOX_STYLE) {
    let body = wide(text);
    let caption = wide(APP_NAME);
    // SAFETY: 文字列はどちらも NUL 終端で、呼び出しの間生きている。持ち主のウィンドウは無し（NULL）。
    unsafe { MessageBoxW(null_mut(), body.as_ptr(), caption.as_ptr(), MB_OK | style) };
}

/// 二重に起動されたことを知らせる。
pub fn show_already_running() {
    message_box(
        "noZEN は既に起動しています。\n終了するときはタスクトレイのアイコンを右クリックしてください。",
        MB_ICONINFORMATION,
    );
}

/// 続けられない失敗を知らせる。
pub fn show_error(text: &str) {
    message_box(text, MB_ICONERROR);
}
