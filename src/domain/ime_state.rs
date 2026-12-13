//! IME の状態の値と、そこから決まる書き込み。

/// IME の変換モード。ビットの意味は IMM32 の `IME_CMODE_*` と同じ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConversionMode(pub u32);

impl ConversionMode {
    /// かな（ひらがな・カタカナ）
    pub const NATIVE: u32 = 0x01;
    pub const KATAKANA: u32 = 0x02;
    /// 全角
    pub const FULLSHAPE: u32 = 0x08;
    /// ローマ字入力（IME によっては立てない）
    pub const ROMAN: u32 = 0x10;

    /// `flag` のビットが立っているか。
    const fn has(self, flag: u32) -> bool {
        self.0 & flag != 0
    }

    /// 全角だけをやめた値。ほかのビット（ローマ字入力など）は保つ。
    #[must_use]
    pub const fn to_halfwidth(self) -> Self {
        Self(self.0 & !Self::FULLSHAPE)
    }

    /// ひらがなにした値。ほかのビット（ローマ字入力など）は保つ。
    #[must_use]
    pub const fn to_hiragana(self) -> Self {
        Self((self.0 | Self::NATIVE | Self::FULLSHAPE) & !Self::KATAKANA)
    }
}

/// IME への書き込み 1 回分。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImeWrite {
    Conversion(ConversionMode),
    Open(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImeState {
    pub open: bool,
    pub conversion: ConversionMode,
}

impl ImeState {
    /// 全角英数: IME が開いていて、かなではなく、全角。
    #[must_use]
    pub const fn is_fullwidth_alnum(&self) -> bool {
        self.open
            && !self.conversion.has(ConversionMode::NATIVE)
            && self.conversion.has(ConversionMode::FULLSHAPE)
    }

    /// 全角英数を半角英数（IME オフ）に戻すために、この順で書き込む内容。
    ///
    /// 1. 半角英数: Copilot Keyboard は全角英数からひらがなへの書き込みを拒否するが、
    ///    半角英数への書き込みは受け付ける（実機で確認）。
    /// 2. ひらがな: 次に IME をオンにしたときの入力モード。受け付けない IME もある。
    /// 3. IME オフ
    ///
    /// オフにするだけだと変換モードが全角英数のまま残り、次に半角/全角キーで
    /// IME をオンにすると全角英数に戻ってしまう（Copilot Keyboard で確認）。
    #[must_use]
    pub const fn revert_writes(&self) -> [ImeWrite; 3] {
        [
            ImeWrite::Conversion(self.conversion.to_halfwidth()),
            ImeWrite::Conversion(self.conversion.to_hiragana()),
            ImeWrite::Open(false),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Copilot Keyboard の実測値（ROMAN を立てない）
    const COPILOT_HIRAGANA: u32 = 0x09;
    const COPILOT_ZEN_KATA: u32 = 0x0B;
    const COPILOT_HAN_KATA: u32 = 0x03;
    const COPILOT_ZEN_EISU: u32 = 0x08;
    const COPILOT_HAN_EISU: u32 = 0x00;
    // Microsoft IME で一般的な値（ROMAN を立てる）
    const MS_HIRAGANA: u32 = 0x19;
    const MS_ZEN_KATA: u32 = 0x1B;
    const MS_HAN_KATA: u32 = 0x13;
    const MS_ZEN_EISU: u32 = 0x18;
    const MS_HAN_EISU: u32 = 0x10;

    fn state(open: bool, conversion: u32) -> ImeState {
        ImeState {
            open,
            conversion: ConversionMode(conversion),
        }
    }

    #[test]
    fn detects_only_fullwidth_alnum() {
        assert!(state(true, COPILOT_ZEN_EISU).is_fullwidth_alnum());
        assert!(state(true, MS_ZEN_EISU).is_fullwidth_alnum());
        for mode in [
            COPILOT_HIRAGANA,
            COPILOT_ZEN_KATA,
            COPILOT_HAN_KATA,
            COPILOT_HAN_EISU,
            MS_HIRAGANA,
            MS_ZEN_KATA,
            MS_HAN_KATA,
            MS_HAN_EISU,
        ] {
            assert!(!state(true, mode).is_fullwidth_alnum(), "{mode:#x}");
        }
    }

    #[test]
    fn closed_ime_is_never_fullwidth_alnum() {
        assert!(!state(false, COPILOT_ZEN_EISU).is_fullwidth_alnum());
    }

    #[test]
    fn reverting_writes_halfwidth_then_hiragana_then_closes() {
        use ImeWrite::{Conversion, Open};
        assert_eq!(
            state(true, COPILOT_ZEN_EISU).revert_writes(),
            [
                Conversion(ConversionMode(COPILOT_HAN_EISU)),
                Conversion(ConversionMode(COPILOT_HIRAGANA)),
                Open(false),
            ]
        );
        assert_eq!(
            state(true, MS_ZEN_EISU).revert_writes(),
            [
                Conversion(ConversionMode(MS_HAN_EISU)),
                Conversion(ConversionMode(MS_HIRAGANA)),
                Open(false),
            ]
        );
    }
}
