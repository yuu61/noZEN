//! infrastructure と presentation が共有する、Win32 API に値を渡すための小道具。

/// NUL 終端の UTF-16。Win32 の `PCWSTR` 引数に渡す。
#[must_use]
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// Win32 の構造体の `cbSize` などに入れる大きさ。
///
/// u32 に収まらない構造体は無いが、万一のときは `u32::MAX` を渡し、API に不正な大きさとして断らせる。
#[must_use]
pub fn cb_size<T>() -> u32 {
    u32::try_from(size_of::<T>()).unwrap_or(u32::MAX)
}
