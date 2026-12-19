// The taskbar surface: our own window over the real taskbar, with DWM acrylic behind it.
// Nothing is injected into Explorer and nothing is patched, so a crash or a kill leaves Windows
// exactly as it was. The overlay follows the taskbar: it re-reads Shell_TrayWnd's rect and
// re-attaches when Explorer restarts.
use std::ffi::c_void;
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateRoundRectRgn, EndPaint, InvalidateRect, SetWindowRgn, StretchDIBits,
    UpdateWindow, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowW, GetWindowRect,
    IsWindow, IsWindowVisible, RegisterClassW, SetWindowPos, ShowWindow, HWND_TOPMOST,
    SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WINDOW_EX_STYLE, WM_ERASEBKGND, WM_PAINT, WNDCLASSW,
    WS_POPUP,
};

/// The pharaonic frieze: a 432x48 tile of ankh, eye of Horus, lotus, djed, sun disc and water,
/// drawn once and embedded as raw BGRA so the app needs no image decoder at runtime.
const TILE_W: i32 = 432;
const TILE_H: i32 = 48;
static TILE: &[u8] = include_bytes!("../assets/pharaoh-tile.bgra");
static mut SHOW_TILE: bool = false;

unsafe extern "system" fn bar_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if SHOW_TILE {
                let mut r = RECT::default();
                let _ = GetWindowRect(hwnd, &mut r);
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                if h > 0 && w > 0 {
                    let mut bi = BITMAPINFO::default();
                    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                    bi.bmiHeader.biWidth = TILE_W;
                    bi.bmiHeader.biHeight = -TILE_H;
                    bi.bmiHeader.biPlanes = 1;
                    bi.bmiHeader.biBitCount = 32;
                    bi.bmiHeader.biCompression = BI_RGB.0;
                    let mut x = 0;
                    while x < w {
                        let _ = StretchDIBits(
                            hdc, x, 0, TILE_W, h, 0, 0, TILE_W, TILE_H,
                            Some(TILE.as_ptr() as *const c_void), &bi, DIB_RGB_COLORS, SRCCOPY,
                        );
                        x += TILE_W;
                    }
                }
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}


// --- per-pixel alpha surface -------------------------------------------------
// The taskbar's clock, icons and Start button are drawn by Windows *under* our window, so an
// opaque surface would hide them. Declared directly against user32/gdi32 so the exact crate
// version's type shapes cannot get in the way of getting this right.
#[link(name = "user32")]
extern "system" {
    fn UpdateLayeredWindow(hwnd: isize, hdcdst: isize, pptdst: *const i32, psize: *const i32,
                           hdcsrc: isize, pptsrc: *const i32, crkey: u32, pblend: *const u8,
                           dwflags: u32) -> i32;
    fn GetDC(hwnd: isize) -> isize;
    fn ReleaseDC(hwnd: isize, hdc: isize) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: isize) -> isize;
    fn CreateDIBSection(hdc: isize, pbmi: *const u32, usage: u32, ppv: *mut *mut c_void,
                        hsec: isize, off: u32) -> isize;
    fn SelectObject(hdc: isize, o: isize) -> isize;
    fn DeleteObject(o: isize) -> i32;
    fn DeleteDC(hdc: isize) -> i32;
}

const GROUND_A: u32 = 0x58;   // the dark ground stays see-through so the clock reads
const GLYPH_A: u32 = 0xEE;
const LINE_A: u32 = 0xFF;
// (0.4.0) nothing is painted under a button: the taskbar's own children (icon buttons, the clock
// block, Start) are enumerated and their rects are left clear, so a glyph is either whole or absent.
const CHILD_MARGIN: i32 = 5;
const RESERVE_LEFT: i32 = 210;   // 0.4.1 fallback: Start and task view
const RESERVE_RIGHT: i32 = 170;  // 0.4.1 fallback: clock and tray

/// Which source the clear zones came from: 1 UI Automation, 2 child windows, 3 reserved ends.
static PATH: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn last_path() -> u8 {
    PATH.load(std::sync::atomic::Ordering::Relaxed)
}

#[link(name = "user32")]
extern "system" {
    fn EnumChildWindows(parent: isize, cb: Option<unsafe extern "system" fn(isize, isize) -> i32>, lp: isize) -> i32;
}

static mut CHILD_RECTS: Vec<(i32, i32, i32, i32)> = Vec::new();

unsafe extern "system" fn enum_child(h: isize, _lp: isize) -> i32 {
    let hwnd = HWND(h as *mut c_void);
    if IsWindowVisible(hwnd).0 != 0 {
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_ok() && r.right > r.left && r.bottom > r.top {
            CHILD_RECTS.push((r.left - CHILD_MARGIN, r.top - CHILD_MARGIN, r.right + CHILD_MARGIN, r.bottom + CHILD_MARGIN));
        }
    }
    1
}

/// Rows of the tile that are the gold rule (bright all the way across) and the glyph slots
/// (runs of columns that carry a glyph), worked out once from the tile itself.
fn tile_shape() -> &'static (Vec<i32>, Vec<(i32, i32)>) {
    use std::sync::OnceLock;
    static SHAPE: OnceLock<(Vec<i32>, Vec<(i32, i32)>)> = OnceLock::new();
    SHAPE.get_or_init(|| {
        let bright = |x: i32, y: i32| {
            let i = ((y * TILE_W + x) * 4) as usize;
            TILE[i + 2] > 110 && TILE[i + 1] > 80
        };
        let mut lines = Vec::new();
        let mut glyph_rows = Vec::new();
        for y in 0..TILE_H {
            let n = (0..TILE_W).filter(|&x| bright(x, y)).count() as i32;
            if n * 100 / TILE_W >= 80 {
                lines.push(y);
            } else {
                glyph_rows.push(y);
            }
        }
        let col_bright = |x: i32| glyph_rows.iter().any(|&y| bright(x, y));
        let mut slots = Vec::new();
        let mut start = -1;
        for x in 0..TILE_W {
            let b = col_bright(x);
            if b && start < 0 {
                start = x;
            }
            if !b && start >= 0 {
                slots.push((start, x));
                start = -1;
            }
        }
        if start >= 0 {
            slots.push((start, TILE_W));
        }
        (lines, slots)
    })
}

unsafe fn paint_layered(hwnd: HWND) -> bool {
    let mut r = RECT::default();
    if GetWindowRect(hwnd, &mut r).is_err() {
        return false;
    }
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 {
        return false;
    }
    let (r0_left, r0_top) = (r.left, r.top);
    // Where the buttons are, in order of preference: UI Automation (the Windows 11 taskbar is
    // XAML and reports no child windows), then classic child HWNDs, then the reserved ends.
    let mut screen_rects = crate::uia::rects();
    let mut path = 1u8;
    if screen_rects.len() < 3 {
        CHILD_RECTS = Vec::new();
        if let Ok(bar) = FindWindowW(w!("Shell_TrayWnd"), windows::core::PCWSTR::null()) {
            EnumChildWindows(bar.0 as isize, Some(enum_child), 0);
        }
        screen_rects = CHILD_RECTS.clone();
        path = 2;
    }
    if screen_rects.len() < 3 {
        path = 3;
    }
    PATH.store(path, std::sync::atomic::Ordering::Relaxed);
    let kids: Vec<(i32, i32, i32, i32)> =
        screen_rects.iter().map(|&(l, t, r, b)| (l - r0_left, t - r0_top, r - r0_left, b - r0_top)).collect();
    let (line_rows, slots) = tile_shape();
    // a column is clear when no button is over it
    let clear_col: Vec<bool> = if path == 3 {
        // Windows told us nothing about its buttons, so a glyph could land under one: the gold rule
        // is drawn and the glyphs are left out. Nothing under a button, on any taskbar layout.
        vec![true; w as usize]
    } else {
        (0..w).map(|x| !kids.iter().any(|&(l, _, r, _)| x >= l && x < r)).collect()
    };
    // a glyph slot is painted whole or not at all
    let mut slot_ok = vec![false; w as usize];
    let mut x0 = 0;
    if path == 3 {
        x0 = w; // no slots: see clear_col above
    }
    while x0 < w {
        for &(sx, ex) in slots {
            let (a0, a1) = (x0 + sx, x0 + ex);
            if a1 > w {
                continue;
            }
            if (a0..a1).all(|x| clear_col[x as usize]) {
                for x in a0..a1 {
                    slot_ok[x as usize] = true;
                }
            }
        }
        x0 += TILE_W;
    }
    let mut buf: Vec<u32> = vec![0; (w * h) as usize];
    for y in 0..h {
        let ty = (y * TILE_H / h).clamp(0, TILE_H - 1);
        let on_line_row = line_rows.contains(&ty);
        for x in 0..w {
            let tx = x % TILE_W;
            let i = ((ty * TILE_W + tx) * 4) as usize;
            let (b, g, rr) = (TILE[i] as u32, TILE[i + 1] as u32, TILE[i + 2] as u32);
            let bright = rr > 110 && g > 80;
            let clear = clear_col[x as usize];
            let glyph = bright && clear && (if on_line_row { true } else { slot_ok[x as usize] });
            let line = glyph && on_line_row;
            let a = if line { LINE_A } else if glyph { GLYPH_A } else { GROUND_A };
            let pm = |c: u32| ((c * a / 255) & 0xFF) << 16 | ((g * a / 255) & 0xFF) << 8 | ((b * a / 255) & 0xFF);
            // BGRA, premultiplied, AC_SRC_ALPHA
            let px = (a << 24) | pm(rr);
            buf[(y * w + x) as usize] = px;
        }
    }

    let screen = GetDC(0);
    let mem = CreateCompatibleDC(screen);
    let mut hdr: [u32; 10] = [40, w as u32, (-h) as u32, 1 | (32 << 16), 0, 0, 0, 0, 0, 0];
    let mut bits: *mut c_void = std::ptr::null_mut();
    let dib = CreateDIBSection(mem, hdr.as_ptr(), 0, &mut bits, 0, 0);
    if dib == 0 || bits.is_null() {
        DeleteDC(mem);
        ReleaseDC(0, screen);
        return false;
    }
    std::ptr::copy_nonoverlapping(buf.as_ptr(), bits as *mut u32, buf.len());
    let old = SelectObject(mem, dib);

    let dst: [i32; 2] = [r.left, r.top];
    let size: [i32; 2] = [w, h];
    let src: [i32; 2] = [0, 0];
    let blend: [u8; 4] = [0, 0, 255, 1]; // AC_SRC_OVER, alpha 255, AC_SRC_ALPHA
    let ok = UpdateLayeredWindow(
        hwnd.0 as isize, screen, dst.as_ptr(), size.as_ptr(), mem, src.as_ptr(), 0,
        blend.as_ptr(), 2, // ULW_ALPHA
    ) != 0;

    SelectObject(mem, old);
    DeleteObject(dib);
    DeleteDC(mem);
    ReleaseDC(0, screen);
    ok
}

fn register_class(inst: windows::Win32::Foundation::HINSTANCE) {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        let cls = WNDCLASSW {
            lpfnWndProc: Some(bar_proc),
            hInstance: inst,
            lpszClassName: w!("ThemeStudioBar"),
            ..Default::default()
        };
        RegisterClassW(&cls);
    });
}

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttributeData {
    attribute: u32,
    data: *mut c_void,
    size: usize,
}

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

type SetWca = unsafe extern "system" fn(HWND, *mut WindowCompositionAttributeData) -> i32;

fn set_wca() -> Option<SetWca> {
    unsafe {
        let user32 = LoadLibraryW(&HSTRING::from("user32.dll")).ok()?;
        let f = GetProcAddress(user32, windows::core::s!("SetWindowCompositionAttribute"))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, SetWca>(f))
    }
}

/// The real taskbar, when it is there and horizontal.
pub fn taskbar_rect() -> Option<RECT> {
    unsafe {
        let tray = FindWindowW(&HSTRING::from("Shell_TrayWnd"), windows::core::PCWSTR::null()).ok()?;
        if !IsWindowVisible(tray).as_bool() {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(tray, &mut r).ok()?;
        if r.right - r.left <= r.bottom - r.top {
            return None;
        }
        Some(r)
    }
}

pub struct Overlay {
    pub hwnd: HWND,
    /// true when Windows gave us real acrylic; false means a plain tint (reported, never hidden)
    pub acrylic: bool,
}

impl Overlay {
    pub fn create() -> Option<Overlay> {
        unsafe {
            let inst = GetModuleHandleW(None).ok()?;
            register_class(inst.into());
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0x00000020 | 0x00000008 | 0x08000000), // TOOLWINDOW | TOPMOST | NOACTIVATE
                w!("ThemeStudioBar"),
                w!("Theme Studio bar"),
                WS_POPUP,
                0, 0, 100, 40,
                None, None, Some(inst.into()), None,
            )
            .ok()?;
            Some(Overlay { hwnd, acrylic: false })
        }
    }

    /// Place the surface over the taskbar, tinted, rounded, and blurred if Windows allows it.
    /// (0.3.0) the pharaonic preset draws the frieze instead of a plain tint.
    pub fn set_frieze(&mut self, on: bool) {
        unsafe {
            SHOW_TILE = on;
            if on {
                paint_layered(self.hwnd);
            } else {
                let _ = InvalidateRect(Some(self.hwnd), None, true);
                let _ = UpdateWindow(self.hwnd);
            }
        }
    }

    pub fn attach(&mut self, r: RECT, tint: u32, opacity: u8, radius: i32) -> bool {
        unsafe {
            let w = r.right - r.left;
            let h = r.bottom - r.top;
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), r.left, r.top, w, h, SWP_NOACTIVATE);
            if radius > 0 {
                let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, radius * 2, radius * 2);
                let _ = SetWindowRgn(self.hwnd, Some(rgn), true);
            }
            let mut acrylic = false;
            if let Some(f) = set_wca() {
                // ABGR with the alpha the user chose
                let color = ((opacity as u32) << 24) | ((tint & 0xFF) << 16) | (tint & 0x00FF_00) | ((tint >> 16) & 0xFF);
                let mut policy = AccentPolicy { state: ACCENT_ENABLE_ACRYLICBLURBEHIND, flags: 2, gradient_color: color, animation_id: 0 };
                let mut data = WindowCompositionAttributeData {
                    attribute: WCA_ACCENT_POLICY,
                    data: &mut policy as *mut _ as *mut c_void,
                    size: std::mem::size_of::<AccentPolicy>(),
                };
                acrylic = f(self.hwnd, &mut data) != 0;
                if !acrylic {
                    policy.state = ACCENT_ENABLE_BLURBEHIND;
                    acrylic = f(self.hwnd, &mut data) != 0;
                }
            }
            self.acrylic = acrylic;
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            if unsafe { SHOW_TILE } {
                unsafe { paint_layered(self.hwnd) };
            }
            acrylic
        }
    }

    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    pub fn alive(&self) -> bool {
        unsafe { IsWindow(Some(self.hwnd)).as_bool() }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
