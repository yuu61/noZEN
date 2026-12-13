//! 入力モードが全角英数字に切り替わったら半角英数字に切り替えるユースケース。

use super::ImeGateway;
use crate::domain::{ImeState, InputMode, ModeSwitchDetector};

/// `tick` 1 回の結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// 相手がいない、読めない、または全角英数字への切り替わりではない
    Idle,
    /// 全角英数字への切り替わりを見て、半角英数字への書き込みを送った
    Reverted { before: ImeState },
    /// 全角英数字への切り替わりを見たが、書き込みを届けられなかった
    Failed { before: ImeState },
}

/// フォーカスのあるウィンドウの IME の入力モードが全角英数字に切り替わったら、半角英数字に切り替える。
/// 切り替わった瞬間に 1 度だけ戻し（書き込みの中身は [`ImeState::halfwidth_alnum_writes`]）、
/// 全角英数字のままでも戻し直さない。
pub struct RevertFullwidthAlnum<G: ImeGateway> {
    /// IME を読み書きする手段
    gateway: G,
    /// 入力モードの切り替わりの判定
    detector: ModeSwitchDetector<G::Target>,
}

impl<G: ImeGateway> RevertFullwidthAlnum<G> {
    pub fn new(gateway: G) -> Self {
        Self {
            gateway,
            detector: ModeSwitchDetector::default(),
        }
    }

    /// 一定間隔で呼ぶ。
    pub fn tick(&mut self) -> Outcome {
        let Some((target, state)) = self
            .gateway
            .focused_target()
            .and_then(|focused| Some((focused, self.gateway.read(focused)?)))
        else {
            self.detector.reset();
            return Outcome::Idle;
        };

        if self.detector.observe(target, state.mode()) != Some(InputMode::FullwidthAlnum) {
            return Outcome::Idle;
        }
        let delivered = state
            .halfwidth_alnum_writes()
            .iter()
            .all(|&conversion| self.gateway.write_conversion(target, conversion));
        if delivered {
            Outcome::Reverted { before: state }
        } else {
            Outcome::Failed { before: state }
        }
    }
}

#[cfg(test)]
mod tests {
    use core::cell::{Cell, RefCell};

    use super::*;
    use crate::domain::ConversionMode;

    const HIRAGANA: u32 = 0x09;
    const ZEN_KATA: u32 = 0x0B;
    const ZEN_EISU: u32 = 0x08;
    const HAN_EISU: u32 = 0x00;

    /// 書き込みを記録する IME。
    struct FakeIme {
        focused: Cell<u32>,
        state: Cell<ImeState>,
        writes: RefCell<Vec<ConversionMode>>,
        /// 書き込みを受け付けるか
        honors: bool,
        /// 書き込みを届けられるか
        deliverable: bool,
    }

    impl FakeIme {
        fn new(open: bool, conversion: u32) -> Self {
            Self {
                focused: Cell::new(1),
                state: Cell::new(ImeState {
                    open,
                    conversion: ConversionMode(conversion),
                }),
                writes: RefCell::default(),
                honors: true,
                deliverable: true,
            }
        }

        /// 利用者や IME 自身が入力モードを切り替える。
        fn switch_to(&self, open: bool, conversion: u32) {
            self.state.set(ImeState {
                open,
                conversion: ConversionMode(conversion),
            });
        }
    }

    impl ImeGateway for &FakeIme {
        type Target = u32;

        fn focused_target(&self) -> Option<u32> {
            Some(self.focused.get())
        }
        fn read(&self, _: u32) -> Option<ImeState> {
            Some(self.state.get())
        }
        fn write_conversion(&self, _: u32, conversion: ConversionMode) -> bool {
            self.writes.borrow_mut().push(conversion);
            if self.honors {
                self.state.set(ImeState {
                    conversion,
                    ..self.state.get()
                });
            }
            self.deliverable
        }
    }

    #[test]
    fn switch_to_fullwidth_alnum_is_reverted_once_to_halfwidth_alnum() {
        let ime = FakeIme::new(true, HIRAGANA);
        let mut use_case = RevertFullwidthAlnum::new(&ime);
        assert_eq!(use_case.tick(), Outcome::Idle);

        ime.switch_to(true, ZEN_EISU);
        let before = ime.state.get();
        assert_eq!(use_case.tick(), Outcome::Reverted { before });
        assert_eq!(
            *ime.writes.borrow(),
            [HAN_EISU, HIRAGANA, HAN_EISU].map(ConversionMode)
        );
        // IME はオンのまま半角英数字になる
        assert_eq!(ime.state.get().mode(), InputMode::HalfwidthAlnum);

        for _ in 0_u32..4 {
            assert_eq!(use_case.tick(), Outcome::Idle);
        }
        assert_eq!(ime.writes.borrow().len(), 3);
    }

    #[test]
    fn every_new_switch_to_fullwidth_alnum_is_reverted() {
        let ime = FakeIme::new(true, HIRAGANA);
        let mut use_case = RevertFullwidthAlnum::new(&ime);
        use_case.tick();
        for _ in 0_u32..3 {
            ime.switch_to(true, ZEN_EISU);
            let before = ime.state.get();
            assert_eq!(use_case.tick(), Outcome::Reverted { before });
            use_case.tick();
            ime.switch_to(true, HIRAGANA);
            use_case.tick();
        }
        assert_eq!(ime.writes.borrow().len(), 9);
    }

    #[test]
    fn does_not_keep_writing_when_the_ime_stays_fullwidth() {
        let mut ime = FakeIme::new(true, HIRAGANA);
        ime.honors = false;
        let mut use_case = RevertFullwidthAlnum::new(&ime);
        use_case.tick();
        ime.switch_to(true, ZEN_EISU);
        let before = ime.state.get();
        assert_eq!(use_case.tick(), Outcome::Reverted { before });
        for _ in 0_u32..10 {
            assert_eq!(use_case.tick(), Outcome::Idle);
        }
        assert_eq!(ime.writes.borrow().len(), 3);
    }

    #[test]
    fn fullwidth_alnum_without_a_switch_is_left_alone() {
        let ime = FakeIme::new(true, ZEN_EISU);
        let mut use_case = RevertFullwidthAlnum::new(&ime);
        for _ in 0_u32..4 {
            assert_eq!(use_case.tick(), Outcome::Idle);
        }
        // フォーカスが全角英数字のウィンドウへ移っただけでも書き込まない
        ime.focused.set(2);
        assert_eq!(use_case.tick(), Outcome::Idle);
        assert!(ime.writes.borrow().is_empty());
    }

    #[test]
    fn switches_to_other_modes_are_left_alone() {
        let ime = FakeIme::new(true, HIRAGANA);
        let mut use_case = RevertFullwidthAlnum::new(&ime);
        use_case.tick();
        for (open, conversion) in [
            (true, ZEN_KATA),
            (true, HAN_EISU),
            (false, HAN_EISU),
            (false, ZEN_EISU),
            (true, HIRAGANA),
        ] {
            ime.switch_to(open, conversion);
            assert_eq!(use_case.tick(), Outcome::Idle, "{open} {conversion:#x}");
        }
        assert!(ime.writes.borrow().is_empty());
    }

    #[test]
    fn reports_undeliverable_writes() {
        let mut ime = FakeIme::new(true, HIRAGANA);
        ime.deliverable = false;
        let mut use_case = RevertFullwidthAlnum::new(&ime);
        use_case.tick();
        ime.switch_to(true, ZEN_EISU);
        let before = ime.state.get();
        assert_eq!(use_case.tick(), Outcome::Failed { before });
    }
}
