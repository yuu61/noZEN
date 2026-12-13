//! 実機の IME で、入力モードが全角英数字に切り替わったら半角英数字に切り替わるかを、
//! 実際の打鍵結果で確かめる。
//!
//! テスト用の入力欄を作って一時的にフォーカスを取り、キー操作で IME を切り替えて文字を打ち、
//! 入った文字で判定する。キーを送る直前に毎回フォーカスがテスト用の入力欄にあることを確かめ、
//! 外れていたら中止する。終わったら元のウィンドウに戻す。
//!
//! 確かめること:
//! 1. 日本語入力中の F9（変換）には手を出さない
//! 2. 全角英数字に切り替わったら、IME はオンのまま半角英数字になる
//!    （Shift+無変換 で切り替える。Copilot Keyboard の既定のキー割り当て）
//! 3. 日本語入力中に Shift+英字 で全角英数字に切り替わったら、続きの英字は半角になる
//!    （直前に F9 で英字を全角にして確定しておくと、IME は全角英数字を選ぶ）
//! 4. その後、``Alt+` `` で ひらがな に戻れる
//!
//! 使い方（実行中の十数秒間はキーボードに触らない）:
//!   cargo run --example selftest                 noZEN と同じ処理をこのプログラム内で回す
//!   cargo run --example selftest -- --external   起動中の noZEN.exe に任せる
#![expect(
    clippy::print_stdout,
    reason = "標準出力に結果を表示するのがこのツールの役目"
)]

mod support;

use core::mem;
use core::time::Duration;
use std::env;
use std::process::ExitCode;
use std::thread;
use std::time::Instant;

use nozen::application::{ImeGateway as _, Outcome, RevertFullwidthAlnum};
use nozen::domain::{ImeState, InputMode};
use nozen::infrastructure::{ImeWindow, Win32ImeGateway};
use support::{Modifier, TestEdit, describe_state, mode_name};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_F9, VK_NONCONVERT, VK_OEM_3, VK_RETURN};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

/// noZEN 本体と同じ読み取り間隔
const TICK: Duration = Duration::from_millis(50);
/// キーを送ってから、IME と noZEN が反応し終わるまで待つ時間
const KEY_WAIT: Duration = Duration::from_millis(250);
/// ひらがな（Copilot Keyboard と Microsoft IME の実測値）
const HIRAGANA: u32 = 0x09;
/// 半角英数字（同上）
const HALFWIDTH_ALNUM: u32 = 0x00;

fn main() -> ExitCode {
    // SAFETY: 引数を取らない。
    let previous = unsafe { GetForegroundWindow() };
    let result = TestEdit::spawn().and_then(|edit| {
        let checked = if edit.take_focus() {
            run(&edit)
        } else {
            Err("テスト用の入力欄にフォーカスを移せなかった（確認できず）".to_owned())
        };
        edit.set_ime_open(false);
        let cleared = edit.clear();
        edit.quit();
        checked.and(cleared)
    });
    if !previous.is_null() {
        // SAFETY: previous は起動時の前面ウィンドウ。既に無ければ失敗が返るだけ。
        unsafe { SetForegroundWindow(previous) };
    }
    match result {
        Ok(()) => {
            println!("\nOK");
            ExitCode::SUCCESS
        }
        Err(message) => {
            println!("\nNG: {message}");
            ExitCode::FAILURE
        }
    }
}

/// テスト用の入力欄に打鍵しながら、noZEN を回し（`--external` なら起動中の noZEN.exe に任せ）、
/// 見えた入力モードを集める。
struct Session<'edit> {
    /// テスト用の入力欄
    edit: &'edit TestEdit,
    /// IME の読み取り
    gateway: Win32ImeGateway,
    /// テスト用の入力欄の IME
    ime: ImeWindow,
    /// このプログラム内で回す noZEN。`--external` なら `None`
    nozen: Option<RevertFullwidthAlnum<Win32ImeGateway>>,
    /// noZEN を最後に回した時刻
    last_tick: Instant,
    /// このプログラム内の noZEN が半角英数字に切り替えたときの、切り替える前の状態
    reverted_from: Vec<ImeState>,
    /// 見えた入力モード（変わったときだけ記録）
    seen: Vec<InputMode>,
}

impl Session<'_> {
    /// テスト用の入力欄の IME の状態。
    fn read(&self) -> Option<ImeState> {
        self.gateway.read(self.ime)
    }

    /// `duration` だけ、入力モードを見ながら待つ。その間 noZEN を回す。
    fn wait(&mut self, duration: Duration) -> Result<(), String> {
        let started = Instant::now();
        while started.elapsed() < duration {
            if !self.edit.has_focus() {
                return Err("フォーカスがテスト用の入力欄から外れたので中止".into());
            }
            if let Some(state) = self.read()
                && self.seen.last() != Some(&state.mode())
            {
                self.seen.push(state.mode());
            }
            if self.last_tick.elapsed() >= TICK
                && let Some(nozen) = self.nozen.as_mut()
            {
                self.last_tick = Instant::now();
                if let Outcome::Reverted { before } = nozen.tick() {
                    self.reverted_from.push(before);
                }
            }
            thread::sleep(Duration::from_millis(3));
        }
        Ok(())
    }

    /// キーを送り、IME と noZEN が反応し終わるまで待つ。
    fn press(&mut self, vk: u16, modifier: Modifier) -> Result<(), String> {
        self.edit.press(vk, modifier)?;
        self.wait(KEY_WAIT)
    }

    /// 英字キーを順に打つ。
    fn type_letters(&mut self, letters: &str) -> Result<(), String> {
        letters.bytes().try_for_each(|letter| {
            self.press(u16::from(letter.to_ascii_uppercase()), Modifier::Plain)
        })
    }

    /// 入力欄の文字列（確定済み + 未確定）。
    fn text(&self) -> Result<String, String> {
        let (committed, composing) = self.edit.text()?;
        Ok(format!("{committed}{composing}"))
    }

    /// 入力欄を空にし、見えた入力モードと noZEN の切り替え回数の記録を始め直す。
    fn reset_records(&mut self) -> Result<(), String> {
        self.edit.clear()?;
        self.seen.clear();
        self.reverted_from.clear();
        self.wait(Duration::from_millis(100))
    }

    /// 見えた入力モードを取り出す。
    fn take_seen(&mut self) -> Vec<InputMode> {
        mem::take(&mut self.seen)
    }

    /// IME をオンにして ひらがな にし、「a」で「あ」が入ることを確かめる。
    /// 全角英数字から ひらがな への書き込みを拒む IME（Copilot Keyboard）があるので、
    /// いったん半角英数字を経由する。
    fn start_hiragana(&mut self) -> Result<(), String> {
        self.edit.set_ime_open(true);
        self.edit.set_ime_conversion(HALFWIDTH_ALNUM);
        self.edit.set_ime_conversion(HIRAGANA);
        self.wait(Duration::from_millis(100))?;
        self.reset_records()?;
        self.type_letters("a")?;
        let typed = self.text()?;
        self.reset_records()?;
        if typed == "あ" {
            Ok(())
        } else {
            Err(format!(
                "前提を満たせない: ひらがなにしても「a」→「{typed}」（確認できず）"
            ))
        }
    }
}

/// 見えた入力モードを「→」でつなぐ。
fn describe_modes(modes: &[InputMode]) -> String {
    modes
        .iter()
        .map(|&mode| mode_name(mode))
        .collect::<Vec<_>>()
        .join(" → ")
}

/// フォーカス先の IME。テスト用の入力欄のものでなければ失敗する。
fn test_edit_ime(edit: &TestEdit, gateway: Win32ImeGateway) -> Result<ImeWindow, String> {
    gateway
        .focused_target()
        .filter(|target| target.hwnd() == edit.ime_window())
        .ok_or_else(|| "フォーカス先の IME がテスト用の入力欄のものではない".to_owned())
}

/// 確かめる。各項目の結果を表示し、どれかが NG なら失敗する。
fn run(edit: &TestEdit) -> Result<(), String> {
    let gateway = Win32ImeGateway;
    let external = env::args().any(|arg| arg == "--external");
    let mut session = Session {
        edit,
        gateway,
        ime: test_edit_ime(edit, gateway)?,
        nozen: (!external).then(|| RevertFullwidthAlnum::new(gateway)),
        last_tick: Instant::now(),
        reverted_from: Vec::new(),
        seen: Vec::new(),
    };
    println!(
        "noZEN: {}\n",
        if external {
            "起動中の noZEN.exe"
        } else {
            "このプログラム内で回す"
        }
    );
    let checks = [
        f9_is_left_alone(&mut session)?,
        switch_to_fullwidth_alnum_becomes_halfwidth_alnum(&mut session)?,
        shifted_letters_while_typing_japanese_continue_in_halfwidth(&mut session)?,
        toggle_returns_to_hiragana(&mut session)?,
    ];

    println!();
    let mut all_passed = true;
    for (name, passed) in checks {
        println!("[{}] {name}", if passed { "OK" } else { "NG" });
        all_passed &= passed;
    }
    if all_passed {
        Ok(())
    } else {
        Err("上の NG を参照".into())
    }
}

/// 1. ひらがなで「abc」→ F9 と打ち、全角英数字の文字になり、入力モードは変わらないこと。
fn f9_is_left_alone(session: &mut Session) -> Result<(&'static str, bool), String> {
    session.start_hiragana()?;
    session.type_letters("abc")?;
    session.press(VK_F9, Modifier::Plain)?;
    let typed = session.text()?;
    let seen = session.take_seen();
    println!(
        "1. ひらがなで abc → F9   : 「{typed}」 入力モード: {}",
        describe_modes(&seen)
    );
    session.reset_records()?;
    Ok((
        "日本語入力中の F9 で全角英数字の文字を入れられる（noZEN は動かない）",
        typed == "ａｂｃ"
            && !seen.contains(&InputMode::FullwidthAlnum)
            && session.reverted_from.is_empty(),
    ))
}

/// 2. ひらがなから Shift+無変換 で全角英数字に切り替え、noZEN が半角英数字にすること。
fn switch_to_fullwidth_alnum_becomes_halfwidth_alnum(
    session: &mut Session,
) -> Result<(&'static str, bool), String> {
    session.start_hiragana()?;
    session.press(VK_NONCONVERT, Modifier::Shift)?;
    let seen = session.take_seen();
    let state = session.read();
    session.type_letters("a")?;
    let typed = session.text()?;
    println!(
        "2. Shift+無変換          : 入力モード: {}  今: {}  「a」→「{typed}」",
        describe_modes(&seen),
        describe_state(state)
    );
    session.reset_records()?;
    if !seen.contains(&InputMode::FullwidthAlnum) {
        return Err(
            "前提を満たせない: Shift+無変換 で全角英数字にならない（この IME では確認できず）"
                .into(),
        );
    }
    Ok((
        "全角英数字に切り替わったら、IME はオンのまま半角英数字になり「a」が入る",
        typed == "a" && state.is_some_and(|known| known.mode() == InputMode::HalfwidthAlnum),
    ))
}

/// 3. 日本語の未確定中に Shift+英字 で全角英数字に切り替わったら、続きの英字が半角になること。
fn shifted_letters_while_typing_japanese_continue_in_halfwidth(
    session: &mut Session,
) -> Result<(&'static str, bool), String> {
    // 英字を F9 で全角にして確定し、IME に全角英数字を選ばせる
    session.start_hiragana()?;
    session.type_letters("a")?;
    session.press(u16::from(b'F'), Modifier::Shift)?;
    session.press(VK_F9, Modifier::Plain)?;
    session.press(VK_RETURN, Modifier::Plain)?;
    session.start_hiragana()?;

    session.type_letters("a")?;
    session.press(u16::from(b'F'), Modifier::Shift)?;
    session.type_letters("oo")?;
    let typed = session.text()?;
    let seen = session.take_seen();
    println!(
        "3. ひらがなで a → Shift+F → oo: 「{typed}」 入力モード: {}",
        describe_modes(&seen)
    );
    session.press(VK_RETURN, Modifier::Plain)?;
    session.reset_records()?;
    if !seen.contains(&InputMode::FullwidthAlnum) {
        return Err(
            "前提を満たせない: IME が全角英数字を選ばなかった（この IME では確認できず）".into(),
        );
    }
    Ok((
        "日本語入力中に Shift+英字 で全角英数字になったら、続きの英字は半角で入る",
        typed.starts_with('あ') && typed.ends_with("oo"),
    ))
}

/// 4. 3 の後（半角英数字）、``Alt+` `` で ひらがな に戻れること。
fn toggle_returns_to_hiragana(session: &mut Session) -> Result<(&'static str, bool), String> {
    let before = session.read();
    session.press(VK_OEM_3, Modifier::Alt)?;
    let after = session.read();
    session.type_letters("a")?;
    let typed = session.text()?;
    println!(
        "4. Alt+`                 : {} → {}  「a」→「{typed}」",
        describe_state(before),
        describe_state(after)
    );
    session.reset_records()?;
    Ok(("その後、Alt+` で ひらがな に戻れる", typed == "あ"))
}
