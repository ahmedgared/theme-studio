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
            let _ = InvalidateRect(Some(self.hwnd), None, true);
            let _ = UpdateWindow(self.hwnd);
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
            let _ = InvalidateRect(Some(self.hwnd), None, true);
            let _ = UpdateWindow(self.hwnd);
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
