//! 名前付きミューテックスによる多重起動防止。

use core::ptr::null;

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows_sys::Win32::System::Threading::CreateMutexW;

use crate::win32::wide;

/// 多重起動防止。名前付きミューテックスを保持している間だけ有効。
pub struct SingleInstance(HANDLE);

impl SingleInstance {
    /// 同じログオンセッションで既に起動していれば `None`。
    #[must_use]
    pub fn acquire(name: &str) -> Option<Self> {
        let mutex_name = wide(&format!("Local\\{name}"));
        // SAFETY: mutex_name は NUL 終端で、呼び出しの間生きている。セキュリティ属性は NULL（既定）。
        let handle = unsafe { CreateMutexW(null(), 0, mutex_name.as_ptr()) };
        // SAFETY: このスレッドの直前のエラーを読むだけ。CreateMutexW の直後に呼ぶ必要がある。
        let last_error = unsafe { GetLastError() };
        // 既に起動していたときも、開いたハンドルは guard を手放して閉じる
        let guard = Self(handle);
        if !handle.is_null() && last_error == ERROR_ALREADY_EXISTS {
            return None;
        }
        // 作成自体に失敗したときは、多重起動防止なしで動かす
        Some(guard)
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: CreateMutexW が返したハンドルで、閉じるのはここだけ。
            unsafe { CloseHandle(self.0) };
        }
    }
}
