//! selftest から使う道具。IME の操作は、テスト用の入力欄の IME にだけ行う。

mod report;
mod test_edit;

pub use report::{describe_outcome, describe_state};
pub use test_edit::TestEdit;
