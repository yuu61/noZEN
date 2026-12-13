//! トレイアイコン（青い角丸に白い「A」）を実行時に描く。

use core::ptr::null_mut;
use core::slice;

use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateBitmap,
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DEFAULT_PITCH,
    DIB_RGB_COLORS, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject,
    DrawTextW, FW_BOLD, GdiFlush, HDC, HGDIOBJ, OUT_DEFAULT_PRECIS, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, HICON, ICONINFO, IDI_APPLICATION, LoadIconW,
};

use crate::win32::{cb_size, wide};

/// 角丸の色（0x00RRGGBB）
const BACKGROUND: u32 = 0x001F_6FEB;
/// 文字の色（COLORREF。白なので RGB の並びは関係ない）
const LETTER: u32 = 0x00FF_FFFF;
/// α を 255 にするビット
const OPAQUE: u32 = 0xFF00_0000;
/// 要求された大きさが小さすぎるときに使う一辺のピクセル数
const MIN_SIDE: u16 = 16;

/// トレイに出すアイコン。自分で描いたものは手放すときに破棄する。
pub struct Icon {
    /// アイコンのハンドル
    handle: HICON,
    /// 自分で描いたか（共有のシステムアイコンは破棄してはいけない）
    drawn: bool,
}

impl Icon {
    /// `requested` ピクセル四方のアイコン。描けなければ既定のアプリアイコン。
    pub fn create(requested: i32) -> Self {
        let side = u16::try_from(requested).unwrap_or(0).max(MIN_SIDE);
        draw(side).map_or_else(
            || Self {
                // SAFETY: 共有のシステムアイコンを読むだけ（インスタンスは NULL）。
                handle: unsafe { LoadIconW(null_mut(), IDI_APPLICATION) },
                drawn: false,
            },
            |handle| Self {
                handle,
                drawn: true,
            },
        )
    }

    /// アイコンのハンドル。`self` を手放した後は使えない。
    pub const fn handle(&self) -> HICON {
        self.handle
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        if self.drawn {
            // SAFETY: CreateIconIndirect で作ったアイコンで、破棄するのはここだけ。
            unsafe { DestroyIcon(self.handle) };
        }
    }
}

/// メモリ DC。手放すときに削除する。
struct MemoryDc(HDC);

impl MemoryDc {
    /// 画面と互換のメモリ DC を作る。
    fn new() -> Option<Self> {
        // SAFETY: NULL を渡すと、画面と互換のメモリ DC を作るだけ。
        let dc = unsafe { CreateCompatibleDC(null_mut()) };
        (!dc.is_null()).then_some(Self(dc))
    }
}

impl Drop for MemoryDc {
    fn drop(&mut self) {
        // SAFETY: CreateCompatibleDC で作った DC で、削除するのはここだけ。
        unsafe { DeleteDC(self.0) };
    }
}

/// GDI オブジェクト（ビットマップやフォント）。手放すときに削除する。
/// DC に選択したまま手放さないこと（削除に失敗して漏れる）。
struct GdiObject(HGDIOBJ);

impl GdiObject {
    /// 作成 API の返り値を引き取る。NULL（作成失敗）なら `None`。
    fn new(handle: HGDIOBJ) -> Option<Self> {
        (!handle.is_null()).then_some(Self(handle))
    }
}

impl Drop for GdiObject {
    fn drop(&mut self) {
        // SAFETY: 作成 API が返したオブジェクトで、削除するのはここだけ。
        unsafe { DeleteObject(self.0) };
    }
}

/// 32bpp・上から下の行順の DIB セクション。ピクセルを直接読み書きできる。
struct Dib {
    /// ビットマップ。`bits` の持ち主
    bitmap: GdiObject,
    /// ピクセルの先頭
    bits: *mut u32,
    /// ピクセルの数
    len: usize,
}

impl Dib {
    /// `side` ピクセル四方の DIB セクションを作る。
    fn new(dc: &MemoryDc, side: u16) -> Option<Self> {
        let len = usize::from(side).checked_mul(usize::from(side))?;
        let info = bitmap_info(side);
        let mut bits = null_mut();
        // SAFETY: info は 32bpp・side 四方の BITMAPINFO で、bits は書き込み先。どちらも呼び出しの間生きている。
        let handle = unsafe {
            CreateDIBSection(
                dc.0,
                &raw const info,
                DIB_RGB_COLORS,
                &raw mut bits,
                null_mut(),
                0,
            )
        };
        let bitmap = GdiObject::new(handle)?;
        (!bits.is_null()).then(|| Self {
            bitmap,
            bits: bits.cast(),
            len,
        })
    }

    /// ピクセルを上の行から並べたもの。GDI で描いた後は `GdiFlush` してから触る。
    const fn pixels_mut(&mut self) -> &mut [u32] {
        // SAFETY: bits は CreateDIBSection が確保した len 個の 32bpp ピクセルで、4 バイト境界に揃っている。
        // 持ち主の bitmap は self と同じだけ生き、&mut self の間はほかに Rust の参照が無い。
        unsafe { slice::from_raw_parts_mut(self.bits, self.len) }
    }
}

/// 32bpp・上から下の行順で `side` ピクセル四方の `BITMAPINFO`。
fn bitmap_info(side: u16) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: cb_size::<BITMAPINFOHEADER>(),
            biWidth: i32::from(side),
            // 負の高さは上から下の行順
            biHeight: i32::from(side).saturating_neg(),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// ピクセル (`x`, `y`) の中心が、`side` 四方の角丸の内側にあるか。
fn inside_rounded_square(x: u16, y: u16, side: u16) -> bool {
    let full = f32::from(side);
    let radius = full / 5.0;
    let (px, py) = (f32::from(x) + 0.5, f32::from(y) + 0.5);
    let (cx, cy) = (
        px.clamp(radius, full - radius),
        py.clamp(radius, full - radius),
    );
    (py - cy).mul_add(py - cy, (px - cx).powi(2)) <= radius * radius
}

/// 上から下へ並んだ `side` 四方のピクセルを、座標つきで回す。
fn for_each_pixel<F>(pixels: &mut [u32], side: u16, mut visit: F)
where
    F: FnMut(&mut u32, u16, u16),
{
    for (row, y) in pixels.chunks_exact_mut(usize::from(side)).zip(0..side) {
        for (pixel, x) in row.iter_mut().zip(0..side) {
            visit(pixel, x, y);
        }
    }
}

/// 「A」に使う太字の Segoe UI。文字の高さは一辺の 85%。
fn letter_font(side: u16) -> Option<GdiObject> {
    // 負の高さはセルではなく文字の高さでの指定
    let height = (i32::from(side).saturating_mul(85) / 100).saturating_neg();
    let face = wide("Segoe UI");
    // SAFETY: face は NUL 終端で、呼び出しの間生きている。
    let font = unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            FW_BOLD.cast_signed(),
            0,
            0,
            0,
            u32::from(DEFAULT_CHARSET),
            u32::from(OUT_DEFAULT_PRECIS),
            u32::from(CLIP_DEFAULT_PRECIS),
            u32::from(ANTIALIASED_QUALITY),
            u32::from(DEFAULT_PITCH),
            face.as_ptr(),
        )
    };
    GdiObject::new(font)
}

/// `dib` の中央に白い「A」を描く。フォントを作れなければ角丸だけのアイコンになる。
fn draw_letter(dc: &MemoryDc, dib: &Dib, side: u16) {
    // SAFETY: dc と dib.bitmap は有効で、dib.bitmap はほかの DC に選択されていない。
    let old_bitmap = unsafe { SelectObject(dc.0, dib.bitmap.0) };
    if let Some(font) = letter_font(side) {
        // SAFETY: dc と font は有効。
        let old_font = unsafe { SelectObject(dc.0, font.0) };
        // SAFETY: dc は有効。
        unsafe { SetBkMode(dc.0, TRANSPARENT.cast_signed()) };
        // SAFETY: dc は有効。
        unsafe { SetTextColor(dc.0, LETTER) };
        let extent = i32::from(side);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: extent,
            bottom: extent,
        };
        let letter = wide("A");
        // SAFETY: letter は NUL 終端（長さ -1 で NUL まで読む）、rect は書き込み可能で、どちらも呼び出しの間生きている。
        unsafe {
            DrawTextW(
                dc.0,
                letter.as_ptr(),
                -1,
                &raw mut rect,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            )
        };
        // SAFETY: dc と old_font は有効。font を外してから、ブロックの終わりで削除する。
        unsafe { SelectObject(dc.0, old_font) };
    }
    // SAFETY: 引数を取らない。CPU からピクセルを触る前に GDI の描画を終わらせる。
    unsafe { GdiFlush() };
    // SAFETY: dc と old_bitmap は有効。dib.bitmap を外して ICONINFO に渡せるようにする。
    unsafe { SelectObject(dc.0, old_bitmap) };
}

/// 全面 0 の 1bpp マスク。α 付きの色ビットマップがあれば使われないが、`ICONINFO` には要る。
fn blank_mask(side: u16) -> Option<GdiObject> {
    // 1bpp の各行は 16 ビット単位で揃える
    let stride = usize::from(side.div_ceil(16)).checked_mul(2)?;
    let bits = vec![0_u8; stride.checked_mul(usize::from(side))?];
    let extent = i32::from(side);
    // SAFETY: bits は stride × side バイトあり、1bpp・side 四方のビットマップが読む大きさを満たす。呼び出しの間生きている。
    let mask = unsafe { CreateBitmap(extent, extent, 1, 1, bits.as_ptr().cast()) };
    GdiObject::new(mask)
}

/// `side` ピクセル四方のアイコンを描く。GDI の資源が足りなければ `None`。
fn draw(side: u16) -> Option<HICON> {
    let dc = MemoryDc::new()?;
    let mut color = Dib::new(&dc, side)?;
    for_each_pixel(color.pixels_mut(), side, |pixel, x, y| {
        *pixel = if inside_rounded_square(x, y, side) {
            BACKGROUND
        } else {
            0
        };
    });
    draw_letter(&dc, &color, side);
    // GDI は α を書かないので、角丸の内側だけ不透明にする
    for_each_pixel(color.pixels_mut(), side, |pixel, x, y| {
        *pixel = if inside_rounded_square(x, y, side) {
            *pixel | OPAQUE
        } else {
            0
        };
    });

    let mask = blank_mask(side)?;
    let info = ICONINFO {
        fIcon: 1,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask.0,
        hbmColor: color.bitmap.0,
    };
    // SAFETY: info の 2 つのビットマップは有効で、どの DC にも選択されていない。
    // CreateIconIndirect は複製を作るので、関数の終わりで元を削除してよい。
    let icon = unsafe { CreateIconIndirect(&raw const info) };
    (!icon.is_null()).then_some(icon)
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::Graphics::Gdi::GetDIBits;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetIconInfo;

    use super::*;

    /// 描いたアイコンの色ビットマップを、行ごとに 0xAARRGGBB で読み出す。
    fn pixel_rows(icon: &Icon, side: u16) -> Vec<Vec<u32>> {
        let mut info = ICONINFO::default();
        // SAFETY: icon は有効なアイコンで、info は書き込み可能。
        assert_ne!(unsafe { GetIconInfo(icon.handle(), &raw mut info) }, 0_i32);
        // GetIconInfo が作った複製は呼び出し側で削除する
        let color = GdiObject::new(info.hbmColor).unwrap();
        let _mask = GdiObject::new(info.hbmMask).unwrap();
        let dc = MemoryDc::new().unwrap();
        let mut bmi = bitmap_info(side);
        let mut out = vec![0_u32; usize::from(side).checked_mul(usize::from(side)).unwrap()];
        // SAFETY: out は side × side 個の u32 で、bmi が示す 32bpp・side 四方を受け取れる。
        let lines = unsafe {
            GetDIBits(
                dc.0,
                color.0,
                0,
                u32::from(side),
                out.as_mut_ptr().cast(),
                &raw mut bmi,
                DIB_RGB_COLORS,
            )
        };
        assert_eq!(lines, i32::from(side));
        out.chunks_exact(usize::from(side))
            .map(<[u32]>::to_vec)
            .collect()
    }

    #[test]
    fn draws_opaque_rounded_square_with_white_letter() {
        for side in [16, 24, 32] {
            let icon = Icon {
                handle: draw(side).unwrap(),
                drawn: true,
            };
            let rows = pixel_rows(&icon, side);
            let middle = usize::from(side / 2);

            assert_eq!(rows[0][0] >> 24_u32, 0_u32, "角は透明 ({side})");
            assert_eq!(
                rows[middle][1] >> 24_u32,
                0xFF_u32,
                "左端の中ほどは不透明 ({side})"
            );
            assert_eq!(rows[middle][1] & 0x00FF_FFFF, BACKGROUND, "背景色 ({side})");
            let white = rows
                .iter()
                .flatten()
                .filter(|&&pixel| pixel & 0x00FF_FFFF >= 0x00F0_F0F0)
                .count();
            let total = usize::from(side).pow(2);
            assert!(white >= total / 20, "白い文字がある ({side}: {white})");
        }
    }
}
