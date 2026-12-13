//! 観測した値を人が読める 1 行にする。

use nozen::domain::{ImeState, InputMode};

/// 入力モードの名前（タスクバーの IME メニューの表記）。
pub const fn mode_name(mode: InputMode) -> &'static str {
    match mode {
        InputMode::Off => "IME オフ",
        InputMode::Hiragana => "ひらがな",
        InputMode::FullwidthKatakana => "全角カタカナ",
        InputMode::FullwidthAlnum => "全角英数字",
        InputMode::HalfwidthKatakana => "半角カタカナ",
        InputMode::HalfwidthAlnum => "半角英数字",
    }
}

/// IME の状態を 1 行で表す。
pub fn describe_state(state: Option<ImeState>) -> String {
    state.map_or_else(
        || "読めない".to_owned(),
        |known| {
            format!(
                "{}（open={} conversion={:#04x}）",
                mode_name(known.mode()),
                known.open,
                known.conversion.0
            )
        },
    )
}
