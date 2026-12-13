//! 全角英数を何回観測したら戻すかの判定。

use super::ImeState;

/// 同じ相手で何回続けて全角英数を観測したら戻すか。
/// 変換中などの一瞬の状態変化で戻してしまわないため、1 回では戻さない。
pub const REQUIRED_STREAK: u32 = 2;

/// 戻しても全角英数のままの相手（書き込みを受け付けない IME）への再試行の間隔を、
/// 最大で `REQUIRED_STREAK << MAX_BACKOFF_SHIFT` 回の観測まで延ばす。
const MAX_BACKOFF_SHIFT: u32 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// 全角英数ではない
    Ignore,
    /// 全角英数だが、まだ戻さない
    Wait,
    /// 戻す
    Revert,
}

/// 観測を積み重ねて、全角英数を戻すタイミングを決める。
/// `T` は観測した相手（フォーカスのあるウィンドウの IME など）。
#[derive(Debug)]
pub struct FullwidthDetector<T> {
    /// 観測を積み重ねている相手
    target: Option<T>,
    /// `target` で続けて全角英数を観測した回数
    streak: u32,
    /// 直前の観測で戻すと判定した
    just_reverted: bool,
    /// 戻したのに全角英数のままだった回数
    misses: u32,
}

impl<T> Default for FullwidthDetector<T> {
    fn default() -> Self {
        Self {
            target: None,
            streak: 0,
            just_reverted: false,
            misses: 0,
        }
    }
}

impl<T: Copy + PartialEq> FullwidthDetector<T> {
    pub fn observe(&mut self, target: T, state: &ImeState) -> Verdict {
        if !state.is_fullwidth_alnum() {
            self.reset();
            return Verdict::Ignore;
        }
        if self.target == Some(target) {
            if self.just_reverted {
                self.misses = self.misses.saturating_add(1);
            }
        } else {
            self.reset();
            self.target = Some(target);
        }
        self.just_reverted = false;
        self.streak = self.streak.saturating_add(1);
        if self.streak >= REQUIRED_STREAK << self.misses.min(MAX_BACKOFF_SHIFT) {
            self.streak = 0;
            self.just_reverted = true;
            Verdict::Revert
        } else {
            Verdict::Wait
        }
    }

    /// 観測できなかったときなど、積み重ねを捨てる。
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use core::iter;

    use super::*;
    use crate::domain::ConversionMode;

    const ZEN_EISU: ImeState = ImeState {
        open: true,
        conversion: ConversionMode(0x08),
    };
    const HIRAGANA: ImeState = ImeState {
        open: true,
        conversion: ConversionMode(0x09),
    };

    /// `Revert` が出るまでの観測回数
    fn observations_until_revert(detector: &mut FullwidthDetector<u32>, target: u32) -> u32 {
        (1..=1000)
            .find(|_| detector.observe(target, &ZEN_EISU) == Verdict::Revert)
            .expect("戻さない")
    }

    #[test]
    fn reverts_after_required_streak() {
        let mut detector = FullwidthDetector::default();
        assert_eq!(observations_until_revert(&mut detector, 1), REQUIRED_STREAK);
    }

    #[test]
    fn other_mode_breaks_streak() {
        let mut detector = FullwidthDetector::default();
        assert_eq!(detector.observe(1, &ZEN_EISU), Verdict::Wait);
        assert_eq!(detector.observe(1, &HIRAGANA), Verdict::Ignore);
        assert_eq!(observations_until_revert(&mut detector, 1), REQUIRED_STREAK);
    }

    #[test]
    fn switching_target_restarts_streak() {
        let mut detector = FullwidthDetector::default();
        assert_eq!(detector.observe(1, &ZEN_EISU), Verdict::Wait);
        assert_eq!(observations_until_revert(&mut detector, 2), REQUIRED_STREAK);
    }

    #[test]
    fn backs_off_while_revert_does_not_stick() {
        let mut detector = FullwidthDetector::default();
        let waits: Vec<u32> = iter::repeat_with(|| observations_until_revert(&mut detector, 1))
            .take(8)
            .collect();
        assert_eq!(
            (REQUIRED_STREAK, MAX_BACKOFF_SHIFT),
            (2, 5),
            "下の期待値の前提"
        );
        assert_eq!(waits, [2, 4, 8, 16, 32, 64, 64, 64]);
    }

    #[test]
    fn successful_revert_clears_backoff() {
        let mut detector = FullwidthDetector::default();
        observations_until_revert(&mut detector, 1);
        observations_until_revert(&mut detector, 1); // 1 回効かなかった
        assert_eq!(detector.observe(1, &HIRAGANA), Verdict::Ignore); // その後は効いた
        assert_eq!(observations_until_revert(&mut detector, 1), REQUIRED_STREAK);
    }
}
