//! IME の状態の値と、そこから決まる入力モード。

/// IME の変換モード。ビットの意味は IMM32 の `IME_CMODE_*` と同じ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConversionMode(pub u32);

impl ConversionMode {
    /// かな（ひらがな・カタカナ）
    pub const NATIVE: u32 = 0x01;
    /// カタカナ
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

/// 入力モード。タスクバーの IME メニューに並ぶ 5 つと、IME オフ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputMode {
    /// IME オフ（直接入力）
    Off,
    /// ひらがな
    Hiragana,
    /// 全角カタカナ
    FullwidthKatakana,
    /// 全角英数字
    FullwidthAlnum,
    /// 半角カタカナ
    HalfwidthKatakana,
    /// 半角英数字
    HalfwidthAlnum,
}

/// フォーカスのあるウィンドウの IME の状態。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImeState {
    /// IME がオンか
    pub open: bool,
    /// 変換モード
    pub conversion: ConversionMode,
}

impl ImeState {
    /// 入力モード。
    #[must_use]
    pub const fn mode(&self) -> InputMode {
        let conversion = self.conversion;
        match (
            self.open,
            conversion.has(ConversionMode::NATIVE),
            conversion.has(ConversionMode::KATAKANA),
            conversion.has(ConversionMode::FULLSHAPE),
        ) {
            (false, _, _, _) => InputMode::Off,
            (true, false, _, true) => InputMode::FullwidthAlnum,
            (true, false, _, false) => InputMode::HalfwidthAlnum,
            (true, true, false, _) => InputMode::Hiragana,
            (true, true, true, true) => InputMode::FullwidthKatakana,
            (true, true, true, false) => InputMode::HalfwidthKatakana,
        }
    }

    /// 入力モードが全角英数字か。
    #[must_use]
    pub const fn is_fullwidth_alnum(&self) -> bool {
        matches!(self.mode(), InputMode::FullwidthAlnum)
    }

    /// 全角英数字から半角英数字にするとき、この順に書き込む変換モード。
    ///
    /// 半角英数字だけを書くと、IME は直前の全角英数字を「切り替え前のモード」として覚え、
    /// 次に半角/全角（``Alt+` ``）を押すと全角英数字に戻ってしまう（Copilot Keyboard で確認）。
    /// 間にひらがなを挟み、半角/全角で ひらがな に戻れるようにする。
    /// 未確定の文字列は保たれ、続きの英字は半角で入る（Copilot Keyboard と Microsoft IME で確認）。
    #[must_use]
    pub const fn halfwidth_alnum_writes(&self) -> [ConversionMode; 3] {
        let halfwidth = self.conversion.to_halfwidth();
        [halfwidth, halfwidth.to_hiragana(), halfwidth]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Copilot Keyboard と Microsoft IME の実測値（ROMAN を立てない）
    const HIRAGANA: u32 = 0x09;
    const ZEN_KATA: u32 = 0x0B;
    const HAN_KATA: u32 = 0x03;
    const ZEN_EISU: u32 = 0x08;
    const HAN_EISU: u32 = 0x00;
    // ROMAN を立てる IME での値
    const ROMAN_HIRAGANA: u32 = 0x19;
    const ROMAN_ZEN_EISU: u32 = 0x18;
    const ROMAN_HAN_EISU: u32 = 0x10;

    fn state(open: bool, conversion: u32) -> ImeState {
        ImeState {
            open,
            conversion: ConversionMode(conversion),
        }
    }

    #[test]
    fn maps_conversion_bits_to_input_modes() {
        for (conversion, mode) in [
            (HIRAGANA, InputMode::Hiragana),
            (ZEN_KATA, InputMode::FullwidthKatakana),
            (HAN_KATA, InputMode::HalfwidthKatakana),
            (ZEN_EISU, InputMode::FullwidthAlnum),
            (HAN_EISU, InputMode::HalfwidthAlnum),
            (ROMAN_HIRAGANA, InputMode::Hiragana),
            (ROMAN_ZEN_EISU, InputMode::FullwidthAlnum),
            (ROMAN_HAN_EISU, InputMode::HalfwidthAlnum),
        ] {
            assert_eq!(state(true, conversion).mode(), mode, "{conversion:#x}");
        }
    }

    #[test]
    fn closed_ime_is_off_whatever_the_conversion() {
        assert_eq!(state(false, ZEN_EISU).mode(), InputMode::Off);
        assert!(!state(false, ZEN_EISU).is_fullwidth_alnum());
    }

    #[test]
    fn halfwidth_alnum_writes_sandwich_hiragana_and_keep_other_bits() {
        assert_eq!(
            state(true, ZEN_EISU).halfwidth_alnum_writes(),
            [HAN_EISU, HIRAGANA, HAN_EISU].map(ConversionMode)
        );
        assert_eq!(
            state(true, ROMAN_ZEN_EISU).halfwidth_alnum_writes(),
            [ROMAN_HAN_EISU, ROMAN_HIRAGANA, ROMAN_HAN_EISU].map(ConversionMode)
        );
    }
}
