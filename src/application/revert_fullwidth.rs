//! 全角英数を半角英数に戻すユースケース。

use super::ImeGateway;
use crate::domain::{FullwidthDetector, ImeState, ImeWrite, Verdict};

/// `tick` 1 回の結果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// 相手がいない、読めない、または全角英数ではない
    Idle,
    /// 全角英数を観測したが、まだ戻していない
    Pending,
    /// 半角英数に戻す書き込みを送った。効いたかは次の観測で分かる
    Reverted { before: ImeState },
    /// 書き込みを届けられなかった
    Failed { before: ImeState },
}

/// フォーカスのあるウィンドウの IME が全角英数なら半角英数に戻す。
pub struct RevertFullwidthAlnum<G: ImeGateway> {
    /// IME を読み書きする手段
    gateway: G,
    /// 戻すタイミングの判定
    detector: FullwidthDetector<G::Target>,
}

impl<G: ImeGateway> RevertFullwidthAlnum<G> {
    pub fn new(gateway: G) -> Self {
        Self {
            gateway,
            detector: FullwidthDetector::default(),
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

        match self.detector.observe(target, &state) {
            Verdict::Ignore => Outcome::Idle,
            Verdict::Wait => Outcome::Pending,
            Verdict::Revert => {
                let delivered = state.revert_writes().iter().all(|write| match *write {
                    ImeWrite::Conversion(conversion) => {
                        self.gateway.write_conversion(target, conversion)
                    }
                    ImeWrite::Open(open) => self.gateway.write_open(target, open),
                });
                if delivered {
                    Outcome::Reverted { before: state }
                } else {
                    Outcome::Failed { before: state }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use core::cell::{Cell, RefCell};

    use super::*;
    use crate::domain::{ConversionMode, REQUIRED_STREAK};

    const ZEN_EISU: u32 = 0x08;
    const HIRAGANA: u32 = 0x09;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Honors {
        /// 書き込みをすべて受け付ける
        All,
        /// 全角英数からかなへの書き込みだけ拒否する（Copilot Keyboard の実測の挙動）
        AllButKanaFromFullwidth,
        /// 書き込みをすべて無視する
        Nothing,
    }

    /// 書き込みを記録する IME。
    struct FakeIme {
        focused: Option<u32>,
        state: Cell<ImeState>,
        writes: RefCell<Vec<ImeWrite>>,
        honors: Honors,
        deliverable: bool,
    }

    impl FakeIme {
        fn new(open: bool, conversion: u32) -> Self {
            Self {
                focused: Some(1),
                state: Cell::new(ImeState {
                    open,
                    conversion: ConversionMode(conversion),
                }),
                writes: RefCell::default(),
                honors: Honors::All,
                deliverable: true,
            }
        }

        fn closed_with(conversion: u32) -> ImeState {
            ImeState {
                open: false,
                conversion: ConversionMode(conversion),
            }
        }

        /// 半角/全角キーでオンにしたとき
        fn reopen(&self) -> ImeState {
            ImeState {
                open: true,
                ..self.state.get()
            }
        }
    }

    impl ImeGateway for &FakeIme {
        type Target = u32;

        fn focused_target(&self) -> Option<u32> {
            self.focused
        }
        fn read(&self, _: u32) -> Option<ImeState> {
            Some(self.state.get())
        }
        fn write_conversion(&self, _: u32, conversion: ConversionMode) -> bool {
            self.writes
                .borrow_mut()
                .push(ImeWrite::Conversion(conversion));
            let current = self.state.get();
            let refuse = match self.honors {
                Honors::All => false,
                Honors::AllButKanaFromFullwidth => {
                    current.is_fullwidth_alnum() && conversion.0 & ConversionMode::NATIVE != 0
                }
                Honors::Nothing => true,
            };
            if !refuse {
                self.state.set(ImeState {
                    conversion,
                    ..current
                });
            }
            self.deliverable
        }
        fn write_open(&self, _: u32, open: bool) -> bool {
            self.writes.borrow_mut().push(ImeWrite::Open(open));
            if self.honors != Honors::Nothing {
                self.state.set(ImeState {
                    open,
                    ..self.state.get()
                });
            }
            self.deliverable
        }
    }

    /// `Pending` 以外が出るまで回し、(回数, 結果) を返す。
    fn tick_until_decided(use_case: &mut RevertFullwidthAlnum<&FakeIme>) -> (u32, Outcome) {
        (1..=1000)
            .map(|n| (n, use_case.tick()))
            .find(|&(_, outcome)| outcome != Outcome::Pending)
            .unwrap()
    }

    #[test]
    fn reverts_to_ime_off_with_hiragana_for_next_open() {
        let ime = FakeIme::new(true, ZEN_EISU);
        let mut use_case = RevertFullwidthAlnum::new(&ime);

        let before = ime.state.get();
        assert_eq!(
            tick_until_decided(&mut use_case),
            (REQUIRED_STREAK, Outcome::Reverted { before })
        );
        assert_eq!(*ime.writes.borrow(), before.revert_writes());
        assert_eq!(ime.state.get(), FakeIme::closed_with(HIRAGANA));

        // 戻った後は何もしない
        for _ in 0..REQUIRED_STREAK * 2 {
            assert_eq!(use_case.tick(), Outcome::Idle);
        }
        assert_eq!(ime.writes.borrow().len(), 3);
    }

    #[test]
    fn reopening_does_not_return_to_fullwidth_even_if_ime_refuses_kana_from_fullwidth() {
        let mut ime = FakeIme::new(true, ZEN_EISU);
        ime.honors = Honors::AllButKanaFromFullwidth;
        let mut use_case = RevertFullwidthAlnum::new(&ime);

        let before = ime.state.get();
        assert_eq!(
            tick_until_decided(&mut use_case).1,
            Outcome::Reverted { before }
        );
        assert!(!ime.state.get().open);
        assert!(!ime.reopen().is_fullwidth_alnum());
    }

    #[test]
    fn leaves_other_modes_alone() {
        for (open, conversion) in [
            (true, 0x09),
            (true, 0x0B),
            (true, 0x03),
            (true, 0x00),
            (true, 0x19),
            (true, 0x10),
            (false, ZEN_EISU),
        ] {
            let ime = FakeIme::new(open, conversion);
            let mut use_case = RevertFullwidthAlnum::new(&ime);
            for _ in 0..REQUIRED_STREAK * 2 {
                assert_eq!(use_case.tick(), Outcome::Idle, "{open} {conversion:#x}");
            }
            assert!(ime.writes.borrow().is_empty());
        }
    }

    #[test]
    fn does_nothing_without_focus() {
        let mut ime = FakeIme::new(true, ZEN_EISU);
        ime.focused = None;
        let mut use_case = RevertFullwidthAlnum::new(&ime);
        for _ in 0..REQUIRED_STREAK * 2 {
            assert_eq!(use_case.tick(), Outcome::Idle);
        }
        assert!(ime.writes.borrow().is_empty());
    }

    #[test]
    fn reports_undeliverable_writes() {
        let mut ime = FakeIme::new(true, ZEN_EISU);
        ime.honors = Honors::Nothing;
        ime.deliverable = false;
        let mut use_case = RevertFullwidthAlnum::new(&ime);
        let before = ime.state.get();
        assert_eq!(
            tick_until_decided(&mut use_case).1,
            Outcome::Failed { before }
        );
    }

    #[test]
    fn retries_less_often_when_ime_ignores_writes() {
        let mut ime = FakeIme::new(true, ZEN_EISU);
        ime.honors = Honors::Nothing;
        let mut use_case = RevertFullwidthAlnum::new(&ime);
        let (first, _) = tick_until_decided(&mut use_case);
        let (second, _) = tick_until_decided(&mut use_case);
        let (third, _) = tick_until_decided(&mut use_case);
        assert!(first < second && second < third, "{first} {second} {third}");
    }
}
