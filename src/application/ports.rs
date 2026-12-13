//! ユースケースが外側に求める口。

use crate::domain::{ConversionMode, ImeState};

/// IME を読み書きする手段。実装は infrastructure にある。
pub trait ImeGateway {
    /// 読み書きする相手（入力フォーカスのあるウィンドウの IME）。
    type Target: Copy + PartialEq;

    fn focused_target(&self) -> Option<Self::Target>;
    fn read(&self, target: Self::Target) -> Option<ImeState>;
    /// 書き込みを届けられたら true。IME が受け付けたかどうかは、読み直さないと分からない。
    fn write_conversion(&self, target: Self::Target, conversion: ConversionMode) -> bool;
    /// 書き込みを届けられたら true。
    fn write_open(&self, target: Self::Target, open: bool) -> bool;
}
