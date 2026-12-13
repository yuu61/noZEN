//! 実機の IME で、全角英数 → 半角英数への戻しが効くかを、実際の打鍵結果で確かめる。
//!
//! テスト用の入力欄を作って一時的にフォーカスを取り、キー操作で IME を切り替えて
//! 「a」を打ち、入った文字（あ / ａ / a）で判定する。キーは英字・Shift・半角/全角・無変換
//! だけを送り、送る直前に毎回フォーカスがテスト用の入力欄にあることを確かめ、
//! 外れていたら中止する。終わったら元のウィンドウに戻す。
//!
//! 全角英数には Shift+無変換 で入る（Copilot Keyboard の既定のキー割り当て）。
//! この割り当てがない IME では「前提を満たせず確認できない」と表示する。
//!
//! 使い方（実行中の数秒間はキーボードに触らない）:
//!   cargo run --example selftest                 noZEN と同じ処理をこのプログラム内で回す
//!   cargo run --example selftest -- --external   起動中の noZEN.exe が戻すのを待つ
#![expect(
    clippy::print_stdout,
    reason = "標準出力に結果を表示するのがこのツールの役目"
)]

mod support;

use core::time::Duration;
use std::env;
use std::process::ExitCode;
use std::thread;
use std::time::Instant;

use nozen::application::{ImeGateway as _, Outcome, RevertFullwidthAlnum};
use nozen::domain::ImeState;
use nozen::infrastructure::{ImeWindow, Win32ImeGateway};
use support::{TestEdit, describe_outcome, describe_state};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_KANJI, VK_NONCONVERT};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

fn main() -> ExitCode {
    // SAFETY: 引数を取らない。
    let previous = unsafe { GetForegroundWindow() };
    let result = TestEdit::spawn().and_then(|edit| {
        let checked = if edit.take_focus() {
            run(&edit)
        } else {
            Err("テスト用の入力欄にフォーカスを移せなかった（確認できず）".to_owned())
        };
        edit.close_ime();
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

/// 「a」を打って入った文字（確定 + 未確定）を返し、入力欄を空に戻す。
fn type_a(edit: &TestEdit) -> Result<String, String> {
    let (committed, composing) = edit.type_a()?;
    edit.clear()?;
    Ok(format!("{committed}{composing}"))
}

/// キーを送り、IME が切り替わるのを待つ。
fn press(edit: &TestEdit, vk: u16, shift: bool) -> Result<(), String> {
    edit.press(vk, shift)?;
    thread::sleep(Duration::from_millis(300));
    Ok(())
}

/// フォーカスのある IME ウィンドウ。テスト用の入力欄のものでなければ失敗する。
fn test_edit_ime(edit: &TestEdit, gateway: Win32ImeGateway) -> Result<ImeWindow, String> {
    gateway
        .focused_target()
        .filter(|target| target.hwnd() == edit.ime_window())
        .ok_or_else(|| "フォーカス先の IME がテスト用の入力欄のものではない".to_owned())
}

/// 確かめる。各項目の結果を表示し、どれかが NG なら失敗する。
fn run(edit: &TestEdit) -> Result<(), String> {
    let gateway = Win32ImeGateway;
    let ime = test_edit_ime(edit, gateway)?;
    let read = || gateway.read(ime);
    let external = env::args().any(|arg| arg == "--external");
    let mut checks: Vec<(&str, bool)> = Vec::new();

    // 1. ひらがな
    if read().is_some_and(|state| state.open) {
        press(edit, VK_KANJI, false)?; // いったんオフにしてから
    }
    press(edit, VK_KANJI, false)?;
    let hiragana_state = read();
    let hiragana = type_a(edit)?;
    println!(
        "半角/全角でオン         : {:<36} 「a」→「{hiragana}」",
        describe_state(hiragana_state)
    );
    if hiragana != "あ" {
        return Err("前提を満たせない: 半角/全角キーでひらがなにならない（確認できず）".into());
    }

    // 2. ひらがなで Shift+英字を打っている最中の報告値（誤爆しないか）
    let seen = states_while_typing_shifted_word(edit, &read)?;
    checks.push((
        "ひらがなで Shift+英字を打っている最中に全角英数と誤判定しない",
        !seen.iter().any(ImeState::is_fullwidth_alnum),
    ));

    // 3-4. 全角英数（Shift+無変換）にして、noZEN が戻すのを見る
    let detail = if external {
        let (entered, detail) = enter_fullwidth_and_wait_for_external_nozen(edit, &read)?;
        checks.push(("全角英数を全角英数と判定できる", entered));
        detail
    } else {
        let entered = enter_fullwidth(edit, &read)?;
        checks.push(("全角英数を全角英数と判定できる", entered));
        let (outcome, elapsed) = run_nozen(edit, gateway)?;
        format!("{}, {}ms", describe_outcome(outcome), elapsed.as_millis())
    };
    thread::sleep(Duration::from_millis(100));
    let reverted_state = read();
    let reverted = type_a(edit)?;
    println!(
        "noZEN                   : {:<36} 「a」→「{reverted}」  ({detail})",
        describe_state(reverted_state)
    );
    checks.push(("noZEN が戻すと「a」が入る", reverted == "a"));

    // 5. 半角/全角キー 1 回でひらがなに戻れる
    press(edit, VK_KANJI, false)?;
    let on_state = read();
    let on = type_a(edit)?;
    println!(
        "半角/全角               : {:<36} 「a」→「{on}」",
        describe_state(on_state)
    );
    checks.push((
        "その後、半角/全角キー 1 回で「あ」が入る（全角英数に戻らない）",
        on == "あ",
    ));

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

/// ひらがなで「Shift+W, i, n, d」と打ちながら、読めた IME 状態を集める。
fn states_while_typing_shifted_word<R>(edit: &TestEdit, read: &R) -> Result<Vec<ImeState>, String>
where
    R: Fn() -> Option<ImeState>,
{
    let mut seen: Vec<ImeState> = Vec::new();
    for (vk, shift) in [(b'W', true), (b'I', false), (b'N', false), (b'D', false)] {
        edit.press(u16::from(vk), shift)?;
        let pressed = Instant::now();
        while pressed.elapsed() < Duration::from_millis(100) {
            if let Some(state) = read()
                && !seen.contains(&state)
            {
                seen.push(state);
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
    let (committed, composing) = edit.text()?;
    edit.clear()?;
    println!("ひらがなで Shift+W,i,n,d: 確定「{committed}」 未確定「{composing}」");
    for state in &seen {
        println!("  打鍵中に読めた状態    : {}", describe_state(Some(*state)));
    }
    Ok(seen)
}

/// noZEN 本体と同じ 50ms 間隔で、戻すまで（最大 1 秒）回す。
fn run_nozen(edit: &TestEdit, gateway: Win32ImeGateway) -> Result<(Outcome, Duration), String> {
    let mut use_case = RevertFullwidthAlnum::new(gateway);
    let started = Instant::now();
    let mut outcome = Outcome::Idle;
    for _ in 0_u32..20 {
        if !edit.has_focus() {
            return Err("フォーカスがテスト用の入力欄から外れたので中止".into());
        }
        outcome = use_case.tick();
        // 戻した、または戻せなかったところで止める
        if !matches!(outcome, Outcome::Idle | Outcome::Pending) {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok((outcome, started.elapsed()))
}

/// Shift+無変換で全角英数にし、「ａ」が入ることを確かめる。判定できたかを返す。
fn enter_fullwidth<R>(edit: &TestEdit, read: &R) -> Result<bool, String>
where
    R: Fn() -> Option<ImeState>,
{
    press(edit, VK_NONCONVERT, true)?;
    let state = read();
    let typed = type_a(edit)?;
    println!(
        "Shift+無変換            : {:<36} 「a」→「{typed}」",
        describe_state(state)
    );
    if typed != "ａ" {
        return Err("前提を満たせない: Shift+無変換で全角英数にならない（確認できず）".into());
    }
    Ok(state.is_some_and(|known| known.is_fullwidth_alnum()))
}

/// Shift+無変換で全角英数にし、起動中の noZEN.exe が戻すのを最大 1 秒見張る。
/// noZEN.exe はすぐ戻すので「ａ」を打って確かめる暇はなく、状態の読み取りで見る。
fn enter_fullwidth_and_wait_for_external_nozen<R>(
    edit: &TestEdit,
    read: &R,
) -> Result<(bool, String), String>
where
    R: Fn() -> Option<ImeState>,
{
    edit.press_then_wait(VK_NONCONVERT, true, Duration::ZERO)?;
    let started = Instant::now();
    let mut entered: Option<Instant> = None;
    while started.elapsed() < Duration::from_secs(1) {
        if !edit.has_focus() {
            return Err("フォーカスがテスト用の入力欄から外れたので中止".into());
        }
        let fullwidth = read().is_some_and(|state| state.is_fullwidth_alnum());
        match entered {
            None if fullwidth => entered = Some(Instant::now()),
            Some(at) if !fullwidth => {
                let detail = format!(
                    "全角英数になってから {}ms で noZEN.exe が戻した",
                    at.elapsed().as_millis()
                );
                println!("Shift+無変換            : 全角英数を観測");
                return Ok((true, detail));
            }
            None | Some(_) => {}
        }
        thread::sleep(Duration::from_millis(2));
    }
    if entered.is_none() {
        return Err(
            "前提を満たせない: Shift+無変換で全角英数になったのを観測できない（確認できず）".into(),
        );
    }
    println!("Shift+無変換            : 全角英数を観測");
    Ok((
        true,
        "1 秒待っても全角英数のまま（noZEN.exe は起動している？）".into(),
    ))
}
