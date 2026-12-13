//! 見えないウィンドウでタイマーとタスクトレイのアイコンを持つ。

use core::cell::{Cell, RefCell};
use core::ptr::{null, null_mut};
use std::io;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFY_ICON_MESSAGE,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics, HICON, HMENU, KillTimer,
    MENU_ITEM_FLAGS, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage,
    RegisterClassExW, RegisterWindowMessageW, SM_CXSMICON, SetForegroundWindow, SetTimer,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP,
    WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW,
    WS_OVERLAPPED,
};

use super::icon::Icon;
use crate::APP_NAME;
use crate::win32::{cb_size, wide};

/// トレイのアイコンにかざしたときと、メニューの先頭に出す説明
const TOOLTIP: &str = "noZEN: 全角英数を半角英数に戻します";
/// トレイのアイコンが操作されたときに届くメッセージ
const WM_TRAY: u32 = WM_APP + 1;
/// このウィンドウのトレイアイコンの番号
const TRAY_ID: u32 = 1;
/// `on_tick` を呼ぶタイマー
const TIMER_ID: usize = 1;
/// トレイへの登録に失敗したときに再試行するタイマー
const TRAY_RETRY_TIMER_ID: usize = 2;
/// トレイへの登録を再試行する間隔
const TRAY_RETRY_INTERVAL_MS: u32 = 1000;
/// メニューの「終了」
const MENU_EXIT: usize = 1;

thread_local! {
    /// タイマーごとに呼ぶ処理
    static ON_TICK: RefCell<Option<Box<dyn FnMut()>>> = RefCell::new(None);
    /// トレイに出すアイコン。持ち主は `run` の `Icon`
    static ICON: Cell<HICON> = const { Cell::new(null_mut()) };
    /// Explorer が再起動したときに来るメッセージ。アイコンを登録し直す。
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

/// `interval_ms` ごとに `on_tick` を呼びながら、トレイの「終了」が選ばれるまで常駐する。
///
/// # Errors
///
/// 常駐用のウィンドウやタイマーを作れなかったときの OS のエラー。
pub fn run<F>(interval_ms: u32, on_tick: F) -> io::Result<()>
where
    F: FnMut() + 'static,
{
    ON_TICK.set(Some(Box::new(on_tick)));
    // SAFETY: 定数を渡すだけ。失敗しても既定の DPI 認識のまま動く。
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let hwnd = create_window()?;

    // SAFETY: 定数を渡してシステムの設定値を読むだけ。
    let icon = Icon::create(unsafe { GetSystemMetrics(SM_CXSMICON) });
    ICON.set(icon.handle());
    let taskbar_created = wide("TaskbarCreated");
    // SAFETY: taskbar_created は NUL 終端で、呼び出しの間生きている。
    TASKBAR_CREATED.set(unsafe { RegisterWindowMessageW(taskbar_created.as_ptr()) });
    ensure_tray_icon(hwnd);

    // SAFETY: hwnd はこのスレッドで作ったウィンドウ。コールバックは使わず WM_TIMER で受ける。
    if unsafe { SetTimer(hwnd, TIMER_ID, interval_ms, None) } == 0 {
        let error = io::Error::last_os_error();
        // SAFETY: hwnd はこのスレッドで作ったウィンドウ。WM_DESTROY でトレイから外す。
        unsafe { DestroyWindow(hwnd) };
        return Err(error);
    }
    pump_messages();
    Ok(())
}

/// 表示しない常駐用のウィンドウを作る。
fn create_window() -> io::Result<HWND> {
    // SAFETY: NULL を渡すと、この exe のモジュールハンドルを返すだけ。
    let instance = unsafe { GetModuleHandleW(null()) };
    let class_name = wide("noZEN.Tray");
    let class = WNDCLASSEXW {
        cbSize: cb_size::<WNDCLASSEXW>(),
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        lpszClassName: class_name.as_ptr(),
        ..Default::default()
    };
    // SAFETY: class は cbSize を設定した WNDCLASSEXW で、class_name は NUL 終端。OS がクラス名を複製する。
    if unsafe { RegisterClassExW(&raw const class) } == 0 {
        return Err(io::Error::last_os_error());
    }

    let title = wide(APP_NAME);
    // メッセージ専用ウィンドウでは TaskbarCreated が届かないので、表示しない通常のウィンドウにする
    // SAFETY: クラスは上で登録した。文字列はどちらも NUL 終端で、呼び出しの間生きている。
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        )
    };
    if hwnd.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(hwnd)
    }
}

/// `WM_QUIT` が来るまで、このスレッドのメッセージを配る。
fn pump_messages() {
    let mut msg = MSG::default();
    // SAFETY: msg は書き込み可能で、呼び出しの間生きている。0（WM_QUIT）と -1（エラー）で抜ける。
    while unsafe { GetMessageW(&raw mut msg, null_mut(), 0, 0) } > 0_i32 {
        // SAFETY: msg は GetMessageW が埋めたメッセージ。
        unsafe { TranslateMessage(&raw const msg) };
        // SAFETY: msg は GetMessageW が埋めたメッセージ。
        unsafe { DispatchMessageW(&raw const msg) };
    }
}

/// 常駐用ウィンドウのメッセージ処理。
extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wparam == TRAY_RETRY_TIMER_ID => {
            ensure_tray_icon(hwnd);
            0
        }
        WM_TIMER if wparam == TIMER_ID => {
            tick();
            0
        }
        WM_TRAY => {
            let event = u32::try_from(lparam & 0xFFFF).unwrap_or_default();
            if matches!(event, WM_RBUTTONUP | WM_LBUTTONUP | WM_CONTEXTMENU) {
                show_menu(hwnd);
            }
            0
        }
        WM_DESTROY => {
            on_destroy(hwnd);
            0
        }
        _ if msg != 0 && msg == TASKBAR_CREATED.get() => {
            ensure_tray_icon(hwnd);
            0
        }
        // SAFETY: 受け取ったメッセージをそのまま既定の処理に渡す。
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// `on_tick` を呼ぶ。呼び出し中に再入したら飛ばす。
fn tick() {
    ON_TICK.with(|cell| {
        if let Ok(mut slot) = cell.try_borrow_mut()
            && let Some(on_tick) = slot.as_mut()
        {
            on_tick();
        }
    });
}

/// ウィンドウが閉じられたら、タイマーとトレイのアイコンを片付けてメッセージループを終える。
fn on_destroy(hwnd: HWND) {
    // SAFETY: hwnd はこのスレッドのウィンドウ。動いていないタイマーなら失敗が返るだけ。
    unsafe { KillTimer(hwnd, TIMER_ID) };
    // SAFETY: 同じ。
    unsafe { KillTimer(hwnd, TRAY_RETRY_TIMER_ID) };
    notify_tray(NIM_DELETE, &tray_icon_data(hwnd));
    // SAFETY: 終了コードを渡すだけ。
    unsafe { PostQuitMessage(0) };
}

/// このウィンドウのトレイアイコンの設定。
fn tray_icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: cb_size::<NOTIFYICONDATAW>(),
        hWnd: hwnd,
        uID: TRAY_ID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: ICON.get(),
        ..Default::default()
    };
    // 最後の 1 文字分は NUL 終端のために空けておく
    let room = data.szTip.len().saturating_sub(1);
    for (slot, unit) in data.szTip.iter_mut().zip(TOOLTIP.encode_utf16().take(room)) {
        *slot = unit;
    }
    data
}

/// トレイのアイコンを操作する。成功したら true。
fn notify_tray(message: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) -> bool {
    // SAFETY: data は cbSize を設定した NOTIFYICONDATAW で、呼び出しの間生きている。
    unsafe { Shell_NotifyIconW(message, data) != 0 }
}

/// トレイにアイコンを出す。トレイが唯一の終了手段なので、出せなければ出せるまで再試行する
/// （ログオン直後でタスクバーがまだ無いときなど）。
fn ensure_tray_icon(hwnd: HWND) {
    let data = tray_icon_data(hwnd);
    // NIM_ADD が失敗しても、実は登録済みのことがある（NIM_MODIFY が通れば登録済み）
    if notify_tray(NIM_ADD, &data) || notify_tray(NIM_MODIFY, &data) {
        // SAFETY: hwnd はこのスレッドのウィンドウ。動いていないタイマーなら失敗が返るだけ。
        unsafe { KillTimer(hwnd, TRAY_RETRY_TIMER_ID) };
    } else {
        // SAFETY: hwnd はこのスレッドのウィンドウ。同じ ID なら間隔を設定し直すだけ。
        unsafe { SetTimer(hwnd, TRAY_RETRY_TIMER_ID, TRAY_RETRY_INTERVAL_MS, None) };
    }
}

/// ポップアップメニュー。手放すときに破棄する。
struct PopupMenu(HMENU);

impl PopupMenu {
    /// 空のポップアップメニューを作る。
    fn new() -> Option<Self> {
        // SAFETY: 引数を取らない。
        let menu = unsafe { CreatePopupMenu() };
        (!menu.is_null()).then_some(Self(menu))
    }

    /// 項目を足す。区切り線のような文字の無い項目は `label` を `None` にする。
    fn append(&self, flags: MENU_ITEM_FLAGS, id: usize, label: Option<&str>) {
        let text = label.map(wide);
        let text_ptr = text.as_ref().map_or(null(), Vec::as_ptr);
        // SAFETY: self.0 は有効なメニュー。text_ptr は NUL 終端の文字列か NULL で、呼び出しの間生きている。
        // メニューは文字列を複製する。
        unsafe { AppendMenuW(self.0, flags, id, text_ptr) };
    }
}

impl Drop for PopupMenu {
    fn drop(&mut self) {
        // SAFETY: CreatePopupMenu で作ったメニューで、破棄するのはここだけ。
        unsafe { DestroyMenu(self.0) };
    }
}

/// カーソルの位置にメニューを出し、「終了」が選ばれたらウィンドウを閉じる。
fn show_menu(hwnd: HWND) {
    let Some(menu) = PopupMenu::new() else {
        return;
    };
    menu.append(MF_STRING | MF_GRAYED, 0, Some(TOOLTIP));
    menu.append(MF_SEPARATOR, 0, None);
    menu.append(MF_STRING, MENU_EXIT, Some("終了"));

    let mut cursor = POINT::default();
    // SAFETY: cursor は書き込み可能で、呼び出しの間生きている。失敗したら左上に出るだけ。
    unsafe { GetCursorPos(&raw mut cursor) };
    // これをしないと、メニューの外をクリックしても閉じない
    // SAFETY: hwnd はこのスレッドのウィンドウ。
    unsafe { SetForegroundWindow(hwnd) };
    // SAFETY: menu と hwnd は有効。TPM_RETURNCMD なので、選ばれた項目の ID が返る。
    let command = unsafe {
        TrackPopupMenu(
            menu.0,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            cursor.x,
            cursor.y,
            0,
            hwnd,
            null(),
        )
    };
    // 前面に出した後始末として空のメッセージを送る（TrackPopupMenu の作法）
    // SAFETY: hwnd はこのスレッドのウィンドウ。
    unsafe { PostMessageW(hwnd, WM_NULL, 0, 0) };

    if usize::try_from(command) == Ok(MENU_EXIT) {
        // SAFETY: hwnd はこのスレッドで作ったウィンドウ。WM_DESTROY でトレイから外し、メッセージループを終える。
        unsafe { DestroyWindow(hwnd) };
    }
}
