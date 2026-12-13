//! 観測した値を人が読める 1 行にする。

use nozen::application::Outcome;
use nozen::domain::ImeState;

/// IME の状態を 1 行で表す。
pub fn describe_state(state: Option<ImeState>) -> String {
    state.map_or_else(
        || "読めない".to_owned(),
        |known| {
            format!(
                "open={} conversion={:#04x}{}",
                known.open,
                known.conversion.0,
                if known.is_fullwidth_alnum() {
                    " (全角英数)"
                } else {
                    ""
                }
            )
        },
    )
}

/// `RevertFullwidthAlnum::tick` の結果を 1 行で表す。
pub fn describe_outcome(outcome: Outcome) -> String {
    match outcome {
        Outcome::Idle => "何もしなかった".to_owned(),
        Outcome::Pending => "戻す前に打ち切った".to_owned(),
        Outcome::Reverted { before } => {
            format!("戻した（戻す前: {}）", describe_state(Some(before)))
        }
        Outcome::Failed { before } => {
            format!(
                "書き込みを届けられなかった（{}）",
                describe_state(Some(before))
            )
        }
    }
}
