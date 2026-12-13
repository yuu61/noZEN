//! 他プロセスのウィンドウの IME 状態を読み書きする。
//!
//! TSF の状態は他プロセスから直接触れないため、フォーカスのあるウィンドウの
//! 既定 IME ウィンドウへ `WM_IME_CONTROL` を送る（IMM32 互換レイヤー経由）。

use core::ptr::null_mut;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::Ime::{
    IMC_SETCONVERSIONMODE, IMC_SETOPENSTATUS, ImmGetDefaultIMEWnd,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GUITHREADINFO, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId,
    SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_IME_CONTROL,
};

use crate::application::ImeGateway;
use crate::domain::{ConversionMode, ImeState};
use crate::win32::cb_size;

/// 変換モードを読む `WM_IME_CONTROL` のコマンド（imm.h。windows-sys に定義が無い）
const IMC_GETCONVERSIONMODE: u32 = 0x0001;
/// IME のオン・オフを読む `WM_IME_CONTROL` のコマンド（同上）
const IMC_GETOPENSTATUS: u32 = 0x0005;

/// 応答しないアプリに引きずられて固まらないための待ち時間。
const SEND_TIMEOUT_MS: u32 = 200;

/// 対象ウィンドウの既定 IME ウィンドウ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImeWindow(HWND);

impl ImeWindow {
    /// `hwnd` の入力を受け持つ既定 IME ウィンドウ。
    fn of(hwnd: HWND) -> Option<Self> {
        // SAFETY: HWND は参照外しされない識別子で、無効なら NULL が返るだけ。
        let ime = unsafe { ImmGetDefaultIMEWnd(hwnd) };
        (!ime.is_null()).then_some(Self(ime))
    }

    /// 既定 IME ウィンドウのハンドル。
    #[must_use]
    pub const fn hwnd(self) -> HWND {
        self.0
    }
}

/// `ImeGateway` の Win32 実装。
#[derive(Clone, Copy, Debug, Default)]
pub struct Win32ImeGateway;

impl Win32ImeGateway {
    /// キーボードフォーカスを持つウィンドウ。取れなければ前面ウィンドウ。
    fn focused_window() -> Option<HWND> {
        // SAFETY: 引数を取らない。
        let foreground = unsafe { GetForegroundWindow() };
        if foreground.is_null() {
            return None;
        }
        // SAFETY: foreground は参照外しされない識別子で、既に無ければ 0 が返るだけ。プロセス ID は要らないので NULL。
        let thread = unsafe { GetWindowThreadProcessId(foreground, null_mut()) };
        let mut info = GUITHREADINFO {
            cbSize: cb_size::<GUITHREADINFO>(),
            ..Default::default()
        };
        // SAFETY: info は cbSize を設定した書き込み可能な GUITHREADINFO で、呼び出しの間生きている。
        let found = thread != 0 && unsafe { GetGUIThreadInfo(thread, &raw mut info) } != 0_i32;
        Some(if found && !info.hwndFocus.is_null() {
            info.hwndFocus
        } else {
            foreground
        })
    }

    /// `target` に `WM_IME_CONTROL` を送り、返り値を受け取る。届けられなければ `None`。
    fn send(target: ImeWindow, command: u32, value: isize) -> Option<usize> {
        let wparam = usize::try_from(command).ok()?;
        let mut result = 0_usize;
        // SAFETY: result は呼び出しの間生きている書き込み先。target が既に無ければ失敗が返るだけ。
        let sent = unsafe {
            SendMessageTimeoutW(
                target.0,
                WM_IME_CONTROL,
                wparam,
                value,
                SMTO_ABORTIFHUNG,
                SEND_TIMEOUT_MS,
                &raw mut result,
            )
        };
        (sent != 0).then_some(result)
    }
}

impl ImeGateway for Win32ImeGateway {
    type Target = ImeWindow;

    fn focused_target(&self) -> Option<ImeWindow> {
        ImeWindow::of(Self::focused_window()?)
    }

    fn read(&self, target: ImeWindow) -> Option<ImeState> {
        let open = Self::send(target, IMC_GETOPENSTATUS, 0)? != 0;
        let conversion = u32::try_from(Self::send(target, IMC_GETCONVERSIONMODE, 0)?).ok()?;
        Some(ImeState {
            open,
            conversion: ConversionMode(conversion),
        })
    }

    fn write_conversion(&self, target: ImeWindow, conversion: ConversionMode) -> bool {
        // 成功なら 0 が返るが、IME が受け付けなかったときも 0 が返る（Copilot Keyboard で確認）
        isize::try_from(conversion.0)
            .is_ok_and(|value| Self::send(target, IMC_SETCONVERSIONMODE, value) == Some(0))
    }

    fn write_open(&self, target: ImeWindow, open: bool) -> bool {
        Self::send(target, IMC_SETOPENSTATUS, isize::from(open)) == Some(0)
    }
}
