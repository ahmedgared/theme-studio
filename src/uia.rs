//! (0.4.1) Where the taskbar's own buttons are, asked of Windows.
//!
//! The Windows 11 taskbar is XAML: its icon buttons are not child HWNDs, so enumerating children
//! finds nothing and the frieze would run straight under the icons. UI Automation reports the real
//! rects on both Windows 10 and 11. Nothing here changes anything; it only answers where the
//! buttons are.
use windows::core::{BSTR, HSTRING, PCWSTR};
use windows::Win32::Foundation::RECT;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, TreeScope_Descendants, UIA_ButtonControlTypeId,
    UIA_ClassNamePropertyId, UIA_ControlTypePropertyId, UIA_TextControlTypeId,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowRect};

fn push(v: &mut Vec<(i32, i32, i32, i32)>, r: RECT) {
    if r.right > r.left && r.bottom > r.top {
        v.push((r.left, r.top, r.right, r.bottom));
    }
}

fn by_type(uia: &IUIAutomation, root: &IUIAutomationElement, ty: i32, out: &mut Vec<(i32, i32, i32, i32)>) {
    unsafe {
        let Ok(cond) = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(ty)) else { return };
        let Ok(list) = root.FindAll(TreeScope_Descendants, &cond) else { return };
        let n = list.Length().unwrap_or(0);
        for i in 0..n.min(120) {
            if let Ok(e) = list.GetElement(i) {
                if let Ok(r) = e.CurrentBoundingRectangle() {
                    push(out, r);
                }
            }
        }
    }
}

/// The rects of the taskbar's buttons and of the clock and tray blocks, in screen coordinates.
/// Empty when UI Automation has nothing to say.
pub fn rects() -> Vec<(i32, i32, i32, i32)> {
    let mut out: Vec<(i32, i32, i32, i32)> = Vec::new();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(uia) = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) else {
            return out;
        };
        let Ok(tray) = FindWindowW(&HSTRING::from("Shell_TrayWnd"), PCWSTR::null()) else { return out };
        let Ok(root) = uia.ElementFromHandle(tray) else { return out };

        by_type(&uia, &root, UIA_ButtonControlTypeId.0, &mut out);

        // the clock reads as text on both taskbars; a text block is a no-paint zone too
        let mut texts: Vec<(i32, i32, i32, i32)> = Vec::new();
        by_type(&uia, &root, UIA_TextControlTypeId.0, &mut texts);
        for (l, t, r, b) in texts {
            if r - l <= 200 && b - t <= 60 {
                out.push((l, t, r, b));
            }
        }

        if let Ok(cond) = uia.CreatePropertyCondition(UIA_ClassNamePropertyId, &VARIANT::from(BSTR::from("TrayNotifyWnd"))) {
            if let Ok(e) = root.FindFirst(TreeScope_Descendants, &cond) {
                if let Ok(r) = e.CurrentBoundingRectangle() {
                    push(&mut out, r);
                }
            }
        }
        // the task list itself can cover the whole bar: anything that wide is not a button
        let mut bar = RECT::default();
        if GetWindowRect(tray, &mut bar).is_ok() {
            let width = bar.right - bar.left;
            out.retain(|&(l, _, r, _)| r - l < width - 40);
        }
    }
    out
}
