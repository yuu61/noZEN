//! 別スレッドで動くテスト用の入力欄。

use core::ffi::c_void;
use core::ptr::{self, null, null_mut};
use core::time::Duration;
use std::sync::mpsc::{self, Receiver, SendError, Sender};
use std::thread;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::Input::Ime::{
    CPS_CANCEL, GCS_COMPSTR, IMC_SETCONVERSIONMODE, IMC_SETOPENSTATUS, ImmGetCompositionStringW,
    ImmGetContext, ImmGetDefaultIMEWnd, ImmNotifyIME, ImmReleaseContext, NI_COMPOSITIONSTR,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_MENU, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CreateWindowExW, DestroyWindow, DispatchMessageW, GetClassNameW,
    GetForegroundWindow, GetMessageW, GetWindowTextW, GetWindowThreadProcessId, MSG,
    PostQuitMessage, PostThreadMessageW, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
    SetForegroundWindow, SetWindowTextW, TranslateMessage, WM_APP, WM_IME_CONTROL,
    WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};

/// 応答を待つ上限
const REPLY_TIMEOUT: Duration = Duration::from_secs(2);

/// (確定済みの文字列, 未確定の文字列)
type Text = (String, String);

/// テスト用スレッドへの要求。
#[derive(Clone, Copy)]
enum Request {
    /// 入力欄の文字列を返す
    Text,
    /// 未確定を捨てて入力欄を空にする
    Clear,
    /// 入力欄を閉じてスレッドを終える
    Quit,
}

/// 別スレッドで動くテスト用の入力欄。IMM の呼び出しはそのスレッドで行う。
pub struct TestEdit {
    /// 入力欄
    hwnd: HWND,
    /// 入力欄を持つスレッド
    thread: u32,
    /// 要求の送り先
    requests: Sender<Request>,
    /// 要求への応答
    replies: Receiver<Text>,
}

impl TestEdit {
    /// 入力欄を持つスレッドを起こし、入力欄ができるまで待つ。
    pub fn spawn() -> Result<Self, String> {
        let (request_tx, request_rx) = mpsc::channel();
        let (reply_tx, reply_rx) = mpsc::channel();
        let (init_tx, init_rx) = mpsc::channel();
        thread::spawn(move || serve(&init_tx, &request_rx, &reply_tx));
        let (address, thread_id) = init_rx
            .recv_timeout(REPLY_TIMEOUT)
            .map_err(|error| format!("テスト用の入力欄を作れなかった: {error}"))?;
        Ok(Self {
            hwnd: ptr::with_exposed_provenance_mut::<c_void>(address),
            thread: thread_id,
            requests: request_tx,
            replies: reply_rx,
        })
    }

    /// テスト用スレッドに要求を送り、応答を待つ。
    fn ask(&self, request: Request) -> Result<Text, String> {
        self.requests
            .send(request)
            .map_err(|error| format!("テスト用スレッドが終わっている: {error}"))?;
        self.wake();
        self.replies
            .recv_timeout(REPLY_TIMEOUT)
            .map_err(|error| format!("テスト用スレッドが応答しない: {error}"))
    }

    /// テスト用スレッドに、要求が来たことを知らせる。
    fn wake(&self) {
        // SAFETY: thread はテスト用スレッドの ID。スレッドが終わっていれば失敗が返るだけ。
        unsafe { PostThreadMessageW(self.thread, WM_APP, 0, 0) };
    }

    /// 入力欄の (確定済みの文字列, 未確定の文字列)。
    pub fn text(&self) -> Result<Text, String> {
        self.ask(Request::Text)
    }

    /// 未確定を捨てて入力欄を空にする。
    pub fn clear(&self) -> Result<(), String> {
        self.ask(Request::Clear).map(drop)
    }

    /// 入力欄を閉じ、テスト用スレッドを終える。
    pub fn quit(self) {
        if self.requests.send(Request::Quit).is_ok() {
            self.wake();
            thread::sleep(Duration::from_millis(100));
        }
    }

    /// 入力欄の入力を受け持つ既定 IME ウィンドウ。
    pub fn ime_window(&self) -> HWND {
        // SAFETY: hwnd は参照外しされない識別子で、無効なら NULL が返るだけ。
        unsafe { ImmGetDefaultIMEWnd(self.hwnd) }
    }

    /// 入力欄の IME をオン・オフする。フォーカスに関係なく、この入力欄の IME に直接送る。
    pub fn set_ime_open(&self, open: bool) {
        self.control(IMC_SETOPENSTATUS, isize::from(open));
    }

    /// 入力欄の IME の変換モードを書き込む。フォーカスに関係なく、この入力欄の IME に直接送る。
    pub fn set_ime_conversion(&self, conversion: u32) {
        if let Ok(value) = isize::try_from(conversion) {
            self.control(IMC_SETCONVERSIONMODE, value);
        }
    }

    /// 入力欄の既定 IME ウィンドウに `WM_IME_CONTROL` を送る。
    fn control(&self, command: u32, value: isize) {
        let ime = self.ime_window();
        let Ok(wparam) = usize::try_from(command) else {
            return;
        };
        if ime.is_null() {
            return; // 入力欄が既に無い
        }
        let mut result = 0_usize;
        // SAFETY: result は呼び出しの間生きている書き込み先。ime が既に無ければ失敗が返るだけ。
        unsafe {
            SendMessageTimeoutW(
                ime,
                WM_IME_CONTROL,
                wparam,
                value,
                SMTO_ABORTIFHUNG,
                200,
                &raw mut result,
            )
        };
    }

    /// 前面ウィンドウのクラス名（フォーカスが外れたときの調査用）
    fn foreground_class() -> String {
        let mut buf = [0_u16; 128];
        let capacity = i32::try_from(buf.len()).unwrap_or(0_i32);
        // SAFETY: 引数を取らない。
        let foreground = unsafe { GetForegroundWindow() };
        // SAFETY: buf は capacity 文字分の書き込み先で、呼び出しの間生きている。foreground が無効なら 0 が返るだけ。
        let chars = unsafe { GetClassNameW(foreground, buf.as_mut_ptr(), capacity) };
        utf16_prefix(&buf, usize::try_from(chars).unwrap_or(0))
    }

    /// 入力欄が前面にあるか。
    pub fn has_focus(&self) -> bool {
        // SAFETY: 引数を取らない。
        let foreground = unsafe { GetForegroundWindow() };
        foreground == self.hwnd
    }

    /// 前面スレッドに一時的に入力をつないでからフォーカスを取る。
    pub fn take_focus(&self) -> bool {
        // SAFETY: 引数を取らない。
        let foreground = unsafe { GetForegroundWindow() };
        // SAFETY: foreground は参照外しされない識別子。プロセス ID は要らないので NULL。
        let other = unsafe { GetWindowThreadProcessId(foreground, null_mut()) };
        // SAFETY: 引数を取らない。
        let me = unsafe { GetCurrentThreadId() };
        // 前面スレッドに入力をつなぐと、前面を奪う制限を受けない
        // SAFETY: どちらも実在するスレッドの ID。つなげなければ 0 が返るだけ。
        let attached =
            other != 0 && other != me && unsafe { AttachThreadInput(me, other, 1) } != 0_i32;
        // SAFETY: hwnd はテスト用の入力欄。
        unsafe { SetForegroundWindow(self.hwnd) };
        // SAFETY: hwnd はテスト用の入力欄。
        unsafe { BringWindowToTop(self.hwnd) };
        if attached {
            // SAFETY: 上でつないだものを外す。
            unsafe { AttachThreadInput(me, other, 0) };
        }
        thread::sleep(Duration::from_millis(300));
        self.has_focus()
    }

    /// キーを送る（`modifier` を押したまま `vk` を押して離す）。待たずに戻る。
    /// フォーカスが外れていたら送らずに失敗する。
    pub fn press(&self, vk: u16, modifier: Modifier) -> Result<(), String> {
        if !self.has_focus() {
            return Err(format!(
                "フォーカスがテスト用の入力欄から外れたので中止（前面: {}）",
                Self::foreground_class()
            ));
        }
        let held = match modifier {
            Modifier::Plain => None,
            Modifier::Shift => Some(VK_SHIFT),
            Modifier::Alt => Some(VK_MENU),
        };
        let mut inputs = Vec::with_capacity(4);
        inputs.extend(held.map(|key| key_input(key, false)));
        inputs.push(key_input(vk, false));
        inputs.push(key_input(vk, true));
        inputs.extend(held.map(|key| key_input(key, true)));
        let count = u32::try_from(inputs.len()).map_err(|error| error.to_string())?;
        let size = i32::try_from(size_of::<INPUT>()).map_err(|error| error.to_string())?;
        // SAFETY: inputs は count 個の INPUT で、呼び出しの間生きている。size は INPUT 1 個の大きさ。
        unsafe { SendInput(count, inputs.as_ptr(), size) };
        Ok(())
    }
}

/// キーと一緒に押したままにする修飾キー。
#[derive(Clone, Copy, Debug)]
pub enum Modifier {
    /// なし
    Plain,
    /// Shift
    Shift,
    /// Alt
    Alt,
}

/// キーを 1 回押す、または離す入力。
const fn key_input(vk: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// テスト用スレッドの本体。入力欄を作り、要求に応えながらメッセージを配る。
fn serve(init: &Sender<(usize, u32)>, requests: &Receiver<Request>, replies: &Sender<Text>) {
    let class = wide("EDIT");
    let title = wide("");
    // SAFETY: 文字列はどちらも NUL 終端で、呼び出しの間生きている。親もメニューも無い。
    let edit = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            100,
            100,
            360,
            80,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        )
    };
    // SAFETY: 引数を取らない。
    let thread_id = unsafe { GetCurrentThreadId() };
    if edit.is_null() || init.send((edit.expose_provenance(), thread_id)).is_err() {
        return;
    }

    let mut msg = MSG::default();
    // SAFETY: msg は書き込み可能で、呼び出しの間生きている。0（WM_QUIT）と -1（エラー）で抜ける。
    while unsafe { GetMessageW(&raw mut msg, null_mut(), 0, 0) } > 0_i32 {
        if msg.hwnd.is_null() && msg.message == WM_APP {
            let answered = requests
                .try_iter()
                .try_for_each(|request| answer(edit, request, replies));
            if answered.is_err() {
                break; // 応答の受け手がもういない
            }
            continue;
        }
        // SAFETY: msg は GetMessageW が埋めたメッセージ。
        unsafe { TranslateMessage(&raw const msg) };
        // SAFETY: msg は GetMessageW が埋めたメッセージ。
        unsafe { DispatchMessageW(&raw const msg) };
    }
}

/// 要求に応える。入力欄のスレッドで呼ぶ。
fn answer(edit: HWND, request: Request, replies: &Sender<Text>) -> Result<(), SendError<Text>> {
    match request {
        Request::Text => replies.send(text_of(edit)),
        Request::Clear => {
            // SAFETY: edit はこのスレッドのウィンドウ。
            let imc = unsafe { ImmGetContext(edit) };
            // SAFETY: imc は上で得た入力コンテキスト（NULL なら失敗が返るだけ）。未確定の文字列を捨てさせる。
            unsafe { ImmNotifyIME(imc, NI_COMPOSITIONSTR, CPS_CANCEL, 0) };
            // SAFETY: 上で得た入力コンテキストを返す。
            unsafe { ImmReleaseContext(edit, imc) };
            let empty = wide("");
            // SAFETY: empty は NUL 終端で、呼び出しの間生きている。
            unsafe { SetWindowTextW(edit, empty.as_ptr()) };
            replies.send((String::new(), String::new()))
        }
        Request::Quit => {
            // SAFETY: edit はこのスレッドで作ったウィンドウ。
            unsafe { DestroyWindow(edit) };
            // SAFETY: 終了コードを渡すだけ。
            unsafe { PostQuitMessage(0) };
            Ok(())
        }
    }
}

/// 入力欄の (確定済みの文字列, 未確定の文字列)。入力欄のスレッドで呼ぶ。
fn text_of(edit: HWND) -> Text {
    let mut buf = [0_u16; 256];
    let capacity_chars = i32::try_from(buf.len()).unwrap_or(0_i32);
    let capacity_bytes = u32::try_from(size_of_val(&buf)).unwrap_or(0);
    // SAFETY: buf は capacity_chars 文字分の書き込み先で、呼び出しの間生きている。
    let chars = unsafe { GetWindowTextW(edit, buf.as_mut_ptr(), capacity_chars) };
    let committed = utf16_prefix(&buf, usize::try_from(chars).unwrap_or(0));
    // SAFETY: edit はこのスレッドのウィンドウ。
    let imc = unsafe { ImmGetContext(edit) };
    // SAFETY: imc は上で得た入力コンテキスト（NULL なら失敗が返るだけ）。buf は capacity_bytes バイトの書き込み先。
    let bytes = unsafe {
        ImmGetCompositionStringW(imc, GCS_COMPSTR, buf.as_mut_ptr().cast(), capacity_bytes)
    };
    // SAFETY: 上で得た入力コンテキストを返す。
    unsafe { ImmReleaseContext(edit, imc) };
    let composing = utf16_prefix(&buf, usize::try_from(bytes).unwrap_or(0) / 2);
    (committed, composing)
}

/// `units` の先頭 `len` 文字を文字列にする。足りなければ全部。
fn utf16_prefix(units: &[u16], len: usize) -> String {
    String::from_utf16_lossy(units.get(..len).unwrap_or(units))
}

/// NUL 終端の UTF-16。
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}
