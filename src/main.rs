// استوديو المظهر - Theme Studio. A native Win32 window drawn with GDI: no web view, no browser.
// Slice 1: light/dark for apps and system, transparency, accent colour, and the shared file that
// Finish Island reads so both apps carry one theme.
#![windows_subsystem = "windows"]

mod bar;
mod uia;
mod theme;
mod update;

use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
    InvalidateRect, RoundRect, SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY,
    DEFAULT_CHARSET, DT_CENTER, DT_RIGHT, DT_RTLREADING, DT_SINGLELINE, DT_VCENTER,
    FONT_CLIP_PRECISION, FONT_OUTPUT_PRECISION, FW_BOLD, FW_NORMAL, HBRUSH,
    HDC, HFONT, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, LoadCursorW, RegisterClassW,
    ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, IDC_ARROW, MSG, SW_SHOW, WINDOW_EX_STYLE,
    WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_PAINT, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_SYSMENU,
    WS_VISIBLE, WS_POPUP,
};

const W: i32 = 560;
const H: i32 = 590;

const BG: u32 = 0x0014_141A;
const CARD: u32 = 0x0020_2029;
const TEXT: u32 = 0x00F2_F2F7;
const SOFT: u32 = 0x009A_9AA8;
const ACCENT_ON: u32 = 0x00E8_E4FF;

struct Ui {
    state: theme::State,
    status: String,
    bar_on: bool,
    bar_tint: u32,
    bar_opacity: u8,
    bar_radius: i32,
    frieze: bool,
    update: Option<update::Release>,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    static OVERLAY: RefCell<Option<bar::Overlay>> = const { RefCell::new(None) };
}

fn rgb(v: u32) -> COLORREF { COLORREF(v) }

unsafe fn text(hdc: HDC, s: &str, rc: &mut RECT, size: i32, bold: bool, color: u32, center: bool) {
    let weight = if bold { FW_BOLD.0 as i32 } else { FW_NORMAL.0 as i32 };
    let font: HFONT = CreateFontW(
        size, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET,
        FONT_OUTPUT_PRECISION(0), FONT_CLIP_PRECISION(0), CLEARTYPE_QUALITY,
        0, w!("Segoe UI"),
    );
    let old = SelectObject(hdc, font.into());
    SetTextColor(hdc, rgb(color));
    SetBkMode(hdc, TRANSPARENT);
    let mut buf: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
    let flags = if center { DT_CENTER } else { DT_RIGHT } | DT_RTLREADING | DT_SINGLELINE | DT_VCENTER;
    DrawTextW(hdc, &mut buf, rc as *mut RECT, flags);
    SelectObject(hdc, old);
    let _ = DeleteObject(font.into());
}

unsafe fn fill(hdc: HDC, r: &RECT, color: u32) {
    let b: HBRUSH = CreateSolidBrush(rgb(color));
    FillRect(hdc, r as *const RECT, b);
    let _ = DeleteObject(b.into());
}

unsafe fn pill(hdc: HDC, r: &RECT, color: u32) {
    let b: HBRUSH = CreateSolidBrush(rgb(color));
    let old = SelectObject(hdc, b.into());
    let _ = RoundRect(hdc, r.left, r.top, r.right, r.bottom, 18, 18);
    SelectObject(hdc, old);
    let _ = DeleteObject(b.into());
}

/// One row: a label on the right, two choices on the left.
unsafe fn row(hdc: HDC, y: i32, label: &str, a: &str, b: &str, active: u8) -> [RECT; 2] {
    let mut lr = RECT { left: 40, top: y, right: W - 30, bottom: y + 34 };
    text(hdc, label, &mut lr, 20, false, TEXT, false);
    let w = 92;
    let right = RECT { left: 30, top: y, right: 30 + w, bottom: y + 34 };
    let left = RECT { left: 30 + w + 10, top: y, right: 30 + 2 * w + 10, bottom: y + 34 };
    for (i, (r, s)) in [(&left, a), (&right, b)].iter().enumerate() {
        let on = active == i as u8;
        pill(hdc, r, if on { 0x003A_3A4A } else { CARD });
        let mut tr = **r;
        text(hdc, s, &mut tr, 17, on, if on { ACCENT_ON } else { SOFT }, true);
    }
    [left, right]
}

const SWATCHES: [(u32, &str); 6] = [
    (0x2F6FD0, "أزرق"),
    (0x8B3FD0, "بنفسجي"),
    (0xD04F8B, "وردي"),
    (0xE2537E, "أحمر"),
    (0x2FA36B, "أخضر"),
    (0xE0A02F, "ذهبي"),
];

fn swatch_rects() -> [RECT; 6] {
    let mut out = [RECT::default(); 6];
    for (i, r) in out.iter_mut().enumerate() {
        let x = 30 + i as i32 * 58;
        *r = RECT { left: x, top: 436, right: x + 48, bottom: 480 };
    }
    out
}

unsafe fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);
    let full = RECT { left: 0, top: 0, right: W, bottom: H };
    fill(hdc, &full, BG);

    let mut title = RECT { left: 30, top: 18, right: W - 30, bottom: 56 };
    text(hdc, "استوديو المظهر", &mut title, 26, true, TEXT, false);
    let mut sub = RECT { left: 30, top: 52, right: W - 30, bottom: 76 };
    text(hdc, "مظهر ويندوز، مربوط بالجزيرة", &mut sub, 15, false, SOFT, false);

    let st = UI.with(|u| u.borrow().as_ref().map(|u| (u.state.app_light, u.state.system_light, u.state.transparency, u.state.accent, u.status.clone(), u.bar_on, u.bar_radius)));
    let Some((app_light, system_light, transparency, accent, status, bar_on, bar_radius)) = st else { let _ = EndPaint(hwnd, &ps); return };
    let has_update = UI.with(|u| u.borrow().as_ref().map(|u| u.update.is_some()).unwrap_or(false));

    let frieze_on = UI.with(|u| u.borrow().as_ref().map(|u| u.frieze).unwrap_or(false));
    let pr = RECT { left: 30, top: 84, right: W - 30, bottom: 122 };
    pill(hdc, &pr, if frieze_on { 0x0040_3018 } else { CARD });
    let mut pt = pr;
    text(hdc, "فرعوني ملكي — شريط ولون وثيم واحد", &mut pt, 17, frieze_on, if frieze_on { 0x00F0_D8A0 } else { SOFT }, true);

    row(hdc, 132, "تطبيقات ويندوز", "فاتح", "داكن", if app_light { 0 } else { 1 });
    row(hdc, 184, "وضع النظام", "فاتح", "داكن", if system_light { 0 } else { 1 });
    row(hdc, 236, "الشفافية", "مفعّلة", "متوقفة", if transparency { 0 } else { 1 });

    row(hdc, 288, "شكل شريط المهام", "مفعّل", "متوقّف", if bar_on { 0 } else { 1 });

    let mut sl = RECT { left: 30, top: 328, right: W - 30, bottom: 356 };
    text(hdc, "استدارة الشريط", &mut sl, 17, false, TEXT, false);
    for (i, rad) in [0, 12, 22, 32].iter().enumerate() {
        let x = 30 + i as i32 * 62;
        let r = RECT { left: x, top: 324, right: x + 52, bottom: 360 };
        let on = *rad == bar_radius;
        pill(hdc, &r, if on { 0x003A_3A4A } else { CARD });
        let mut tr = r;
        let label = if *rad == 0 { "حاد".to_string() } else { format!("{rad}") };
        text(hdc, &label, &mut tr, 15, on, if on { ACCENT_ON } else { SOFT }, true);
    }

    let mut nr = RECT { left: 30, top: 368, right: W - 30, bottom: 392 };
    text(hdc, "العائم والأحجام وتوسيط الأيقونات بيد Explorer؛ التطبيق مش بيعدّل Explorer.", &mut nr, 13, false, SOFT, false);

    let mut lr = RECT { left: 30, top: 398, right: W - 30, bottom: 432 };
    text(hdc, "لون التمييز", &mut lr, 20, false, TEXT, false);
    for (i, (c, _)) in SWATCHES.iter().enumerate() {
        let r = swatch_rects()[i];
        pill(hdc, &r, *c);
        if (*c & 0x00FF_FFFF) == (accent & 0x00FF_FFFF) {
            let ring = RECT { left: r.left - 3, top: r.top - 3, right: r.right + 3, bottom: r.bottom + 3 };
            pill(hdc, &ring, ACCENT_ON);
            pill(hdc, &r, *c);
        }
    }

    let label = if has_update { "نزّل وثبّت" } else { "تحقّق" };
    let ur = RECT { left: 30, top: 484, right: 30 + 110, bottom: 518 };
    pill(hdc, &ur, if has_update { 0x003A_3A4A } else { CARD });
    let mut ut = ur;
    text(hdc, label, &mut ut, 16, has_update, if has_update { ACCENT_ON } else { SOFT }, true);
    let mut ul = RECT { left: 30, top: 484, right: W - 30, bottom: 518 };
    text(hdc, "التحديث", &mut ul, 18, false, TEXT, false);

    let mut sr = RECT { left: 30, top: 528, right: W - 30, bottom: 556 };
    text(hdc, &status, &mut sr, 15, false, SOFT, false);
    let _ = EndPaint(hwnd, &ps);
}

fn apply(hwnd: HWND, which: u8, arg: Option<u32>) {
    let outcome: Result<String, String> = UI.with(|u| {
        let mut b = u.borrow_mut();
        let Some(ui) = b.as_mut() else { return Ok(String::new()) };
        let res = match which {
            0 => theme::set_app_light(arg == Some(0)),
            1 => theme::set_system_light(arg == Some(0)),
            2 => theme::set_transparency(arg == Some(0)),
            3 => theme::set_accent(arg.unwrap_or(ui.state.accent)),
            4 => {
                ui.bar_on = arg == Some(0);
                Ok(())
            }
            _ => Ok(()),
        };
        match res {
            Ok(()) => {
                ui.state = theme::read();
                match theme::write_shared(&ui.state) {
                    Ok(()) => Ok("تم التطبيق. الجزيرة بتاخد نفس اللون من غير ما تعمل حاجة.".to_string()),
                    Err(e) => Err(e),
                }
            }
            Err(e) => Err(e),
        }
    });
    UI.with(|u| {
        if let Some(ui) = u.borrow_mut().as_mut() {
            ui.status = match outcome {
                Ok(m) => m,
                Err(e) => e,
            };
        }
    });
    place_bar();
    unsafe { let _ = InvalidateRect(Some(hwnd), None, true); }
}

/// فرعوني ملكي: one preset that sets the bar, the Windows colours and the shared theme together.
fn apply_preset() {
    let _ = theme::set_app_light(false);
    let _ = theme::set_system_light(false);
    let _ = theme::set_transparency(true);
    let _ = theme::set_accent(0xE2BC62);
    UI.with(|u| {
        if let Some(ui) = u.borrow_mut().as_mut() {
            ui.state = theme::read();
            ui.bar_on = true;
            ui.frieze = true;
            ui.bar_tint = 0x1A1208;
            ui.bar_opacity = 0xD0;
            ui.bar_radius = 0;
            let _ = theme::write_shared_named(&ui.state, "pharaoh-royal");
            ui.status = "فرعوني ملكي: الشريط واللون والثيم اتظبطوا مع بعض.".to_string();
        }
    });
}

/// Put our surface on the taskbar, or take it off. Called on every change and every two seconds:
/// the taskbar moves, changes height, and Explorer restarts, and the surface must follow or go.
fn place_bar() {
    let (on, tint, opacity, radius, frieze) = UI.with(|u| {
        let b = u.borrow();
        match b.as_ref() {
            Some(ui) => (ui.bar_on, ui.bar_tint, ui.bar_opacity, ui.bar_radius, ui.frieze),
            None => (false, 0, 0, 0, false),
        }
    });
    if !on {
        OVERLAY.with(|o| { if let Some(ov) = o.borrow().as_ref() { ov.hide(); } });
        return;
    }
    let Some(rect) = bar::taskbar_rect() else {
        OVERLAY.with(|o| { if let Some(ov) = o.borrow().as_ref() { ov.hide(); } });
        UI.with(|u| {
            if let Some(ui) = u.borrow_mut().as_mut() {
                ui.status = "شريط المهام مش ظاهر دلوقتي (مخفي أو على جنب)، فمفيش شكل بيتطبق.".to_string();
            }
        });
        return;
    };
    OVERLAY.with(|o| {
        let mut slot = o.borrow_mut();
        if slot.as_ref().map(|ov| !ov.alive()).unwrap_or(true) {
            *slot = bar::Overlay::create();
        }
        if let Some(ov) = slot.as_mut() {
            let acrylic = ov.attach(rect, tint, opacity, radius);
            ov.set_frieze(frieze);
            if frieze {
                let why = match bar::last_path() {
                    1 => "فرعوني ملكي: النقوش بتسيب مكان زراير شريط المهام والساعة (من ويندوز).",
                    2 => "فرعوني ملكي: النقوش بتسيب مكان زراير شريط المهام (من نوافذ الشريط).",
                    _ => "فرعوني ملكي: مش عارف مكان زراير الشريط، فبيرسم الخط الدهبي بس من غير نقوش.",
                };
                UI.with(|u| {
                    if let Some(ui) = u.borrow_mut().as_mut() {
                        ui.status = why.to_string();
                    }
                });
            }
            UI.with(|u| {
                if let Some(ui) = u.borrow_mut().as_mut() {
                    ui.status = if acrylic {
                        "تم. الشريط بقى عليه لون شفاف حقيقي (أكريليك) من غير أي تعديل على Explorer.".to_string()
                    } else {
                        "تم بلون شفاف عادي: ويندوز رفض الأكريليك على النسخة دي، والشكل اتطبق من غيره.".to_string()
                    };
                }
            });
        }
    });
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => { paint(hwnd); LRESULT(0) }
        WM_ERASEBKGND => LRESULT(1),
        WM_LBUTTONDOWN => {
            let x = (lp.0 & 0xFFFF) as i16 as i32;
            let y = ((lp.0 >> 16) & 0xFFFF) as i16 as i32;
            for (row_i, y0) in [132, 184, 236, 288].iter().enumerate() {
                if y >= *y0 && y < *y0 + 34 {
                    let w = 92;
                    if x >= 30 && x < 30 + w { apply(hwnd, row_i as u8, Some(1)); }
                    else if x >= 30 + w + 10 && x < 30 + 2 * w + 10 { apply(hwnd, row_i as u8, Some(0)); }
                }
            }
            for (i, rad) in [0, 12, 22, 32].iter().enumerate() {
                let x0 = 30 + i as i32 * 62;
                if x >= x0 && x < x0 + 52 && y >= 324 && y < 360 {
                    UI.with(|u| { if let Some(ui) = u.borrow_mut().as_mut() { ui.bar_radius = *rad; } });
                    place_bar();
                    let _ = InvalidateRect(Some(hwnd), None, true);
                }
            }
            if x >= 30 && x < W - 30 && y >= 84 && y < 122 {
                apply_preset();
                place_bar();
                let _ = InvalidateRect(Some(hwnd), None, true);
            }
            if x >= 30 && x < 140 && y >= 484 && y < 518 {
                let found = UI.with(|u| u.borrow().as_ref().and_then(|ui| ui.update.as_ref().map(|r| (r.version.clone(), r.url.clone(), r.sha512.clone(), r.size))));
                match found {
                    Some((version, url, sha512, size)) => {
                        let rel = update::Release { version, url, sha512, size };
                        let msg = match update::install(&rel) {
                            Ok(m) => m,
                            Err(e) => e,
                        };
                        UI.with(|u| { if let Some(ui) = u.borrow_mut().as_mut() { ui.status = msg; } });
                    }
                    None => {
                        let msg = match update::check() {
                            Ok(Some(rel)) => {
                                let v = rel.version.clone();
                                UI.with(|u| { if let Some(ui) = u.borrow_mut().as_mut() { ui.update = Some(rel); } });
                                format!("فيه نسخة {v}. اضغط زر التنزيل والتثبيت.")
                            }
                            Ok(None) => format!("إنت على آخر نسخة ({}).", update::current()),
                            Err(e) => e,
                        };
                        UI.with(|u| { if let Some(ui) = u.borrow_mut().as_mut() { ui.status = msg; } });
                    }
                }
                let _ = InvalidateRect(Some(hwnd), None, true);
            }
            for (i, r) in swatch_rects().iter().enumerate() {
                if x >= r.left - 4 && x < r.right + 4 && y >= r.top - 4 && y < r.bottom + 4 {
                    apply(hwnd, 3, Some(SWATCHES[i].0));
                }
            }
            let _ = wp;
            LRESULT(0)
        }
        WM_TIMER => { place_bar(); LRESULT(0) }
        WM_DESTROY => {
            OVERLAY.with(|o| { if let Some(mut ov) = o.borrow_mut().take() { ov.hide(); } });
            windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn main() {
    let st = theme::read();
    let _ = theme::write_shared(&st);
    UI.with(|u| *u.borrow_mut() = Some(Ui {
        state: st,
        status: "جاهز. أي تغيير هنا بيطبّق على ويندوز.".into(),
        bar_on: false,
        bar_tint: 0x1E1E24,
        bar_opacity: 0xC0,
        bar_radius: 0,
        frieze: false,
        update: None,
    }));

    unsafe {
        let module = GetModuleHandleW(None).unwrap();
        let inst = HINSTANCE(module.0);
        let cls = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: inst,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: w!("ThemeStudio"),
            ..Default::default()
        };
        RegisterClassW(&cls);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("ThemeStudio"),
            w!("استوديو المظهر"),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
            120, 120, W, H,
            None, None, Some(inst), None,
        ).unwrap();
        let _ = ShowWindow(hwnd, SW_SHOW);
        windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(hwnd), 1, 2000, None);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}
