//! 入力モードの切り替わりの判定。

use super::InputMode;

/// 同じ相手（フォーカスのあるウィンドウの IME）で、入力モードが前回の観測から変わったかを判定する。
/// `T` は観測した相手。
#[derive(Debug)]
pub struct ModeSwitchDetector<T> {
    /// 前回観測した相手と入力モード
    last: Option<(T, InputMode)>,
}

impl<T> Default for ModeSwitchDetector<T> {
    fn default() -> Self {
        Self { last: None }
    }
}

impl<T: Copy + PartialEq> ModeSwitchDetector<T> {
    /// 観測を 1 回記録する。同じ相手で入力モードが変わっていれば、切り替わった先を返す。
    /// 相手が変わったとき（フォーカスの移動）は切り替えとはみなさない。
    pub fn observe(&mut self, target: T, mode: InputMode) -> Option<InputMode> {
        let switched = self
            .last
            .is_some_and(|(last_target, last_mode)| last_target == target && last_mode != mode);
        self.last = Some((target, mode));
        switched.then_some(mode)
    }

    /// 観測できなかったときなど、前回の観測を捨てる。
    pub const fn reset(&mut self) {
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_the_mode_switched_to() {
        let mut detector = ModeSwitchDetector::<u32>::default();
        assert_eq!(detector.observe(1, InputMode::Hiragana), None);
        assert_eq!(
            detector.observe(1, InputMode::FullwidthAlnum),
            Some(InputMode::FullwidthAlnum)
        );
        assert_eq!(
            detector.observe(1, InputMode::HalfwidthAlnum),
            Some(InputMode::HalfwidthAlnum)
        );
    }

    #[test]
    fn staying_in_a_mode_is_not_a_switch() {
        let mut detector = ModeSwitchDetector::<u32>::default();
        for _ in 0_u32..5 {
            assert_eq!(detector.observe(1, InputMode::FullwidthAlnum), None);
        }
    }

    #[test]
    fn focus_moving_to_another_target_is_not_a_switch() {
        let mut detector = ModeSwitchDetector::<u32>::default();
        assert_eq!(detector.observe(1, InputMode::Hiragana), None);
        assert_eq!(detector.observe(2, InputMode::FullwidthAlnum), None);
        assert_eq!(
            detector.observe(2, InputMode::HalfwidthAlnum),
            Some(InputMode::HalfwidthAlnum)
        );
    }

    #[test]
    fn reset_forgets_the_last_observation() {
        let mut detector = ModeSwitchDetector::<u32>::default();
        assert_eq!(detector.observe(1, InputMode::Hiragana), None);
        detector.reset();
        assert_eq!(detector.observe(1, InputMode::FullwidthAlnum), None);
    }
}
