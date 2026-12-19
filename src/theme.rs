// Windows theme control: light/dark for apps and for system, transparency, accent colour.
// Every write goes to the current user's own keys, and writing the other value back undoes it,
// so nothing here can leave the machine in a state the app cannot restore.
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    KEY_SET_VALUE, REG_DWORD,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
};

const PERSONALIZE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
const DWM: PCWSTR = w!("Software\\Microsoft\\Windows\\DWM");

fn open(path: PCWSTR, write: bool) -> Option<HKEY> {
    unsafe {
        let mut h = HKEY::default();
        let access = if write { KEY_READ | KEY_SET_VALUE } else { KEY_READ };
        let rc = RegOpenKeyExW(HKEY_CURRENT_USER, path, Some(0), access, &mut h);
        if rc.is_ok() { Some(h) } else { None }
    }
}

fn get_dword(path: PCWSTR, name: PCWSTR) -> Option<u32> {
    unsafe {
        let h = open(path, false)?;
        let mut v: u32 = 0;
        let mut len: u32 = 4;
        let mut ty = REG_DWORD;
        let rc = RegQueryValueExW(h, name, None, Some(&mut ty), Some(&mut v as *mut u32 as *mut u8), Some(&mut len));
        let _ = RegCloseKey(h);
        if rc.is_ok() && len == 4 { Some(v) } else { None }
    }
}

fn set_dword(path: PCWSTR, name: PCWSTR, value: u32) -> bool {
    unsafe {
        let Some(h) = open(path, true) else { return false };
        let rc = RegSetValueExW(h, name, Some(0), REG_DWORD, Some(&value.to_le_bytes()), 4);
        let _ = RegCloseKey(h);
        rc.is_ok()
    }
}

/// Tell the shell and every window that the colours changed, so it applies at once.
fn broadcast() {
    unsafe {
        let mut out: usize = 0;
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(w!("ImmersiveColorSet").as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            1000,
            Some(&mut out),
        );
    }
}

pub struct State {
    pub app_light: bool,
    pub system_light: bool,
    pub transparency: bool,
    pub accent: u32, // 0xRRGGBB
}

fn accent_rgb() -> u32 {
    // ColorizationColor is ARGB; AccentColor is ABGR. Either one names the same colour.
    if let Some(v) = get_dword(DWM, w!("ColorizationColor")) {
        return v & 0x00FF_FFFF;
    }
    if let Some(v) = get_dword(DWM, w!("AccentColor")) {
        let (b, g, r) = (v & 0xFF, (v >> 8) & 0xFF, (v >> 16) & 0xFF);
        return (r << 16) | (g << 8) | b;
    }
    0x2F6FD0
}

pub fn read() -> State {
    State {
        app_light: get_dword(PERSONALIZE, w!("AppsUseLightTheme")).unwrap_or(1) != 0,
        system_light: get_dword(PERSONALIZE, w!("SystemUsesLightTheme")).unwrap_or(0) != 0,
        transparency: get_dword(PERSONALIZE, w!("EnableTransparency")).unwrap_or(1) != 0,
        accent: accent_rgb(),
    }
}

pub fn set_app_light(light: bool) -> Result<(), String> {
    if set_dword(PERSONALIZE, w!("AppsUseLightTheme"), light as u32) {
        broadcast();
        Ok(())
    } else {
        Err("تعذّر الكتابة في إعدادات الوضع الفاتح — ويندوز منع التعديل.".into())
    }
}

pub fn set_system_light(light: bool) -> Result<(), String> {
    if set_dword(PERSONALIZE, w!("SystemUsesLightTheme"), light as u32) {
        broadcast();
        Ok(())
    } else {
        Err("تعذّر الكتابة في إعدادات وضع النظام — ويندوز منع التعديل.".into())
    }
}

pub fn set_transparency(on: bool) -> Result<(), String> {
    if set_dword(PERSONALIZE, w!("EnableTransparency"), on as u32) {
        broadcast();
        Ok(())
    } else {
        Err("تعذّر تغيير الشفافية — ويندوز منع التعديل.".into())
    }
}

pub fn set_accent(rgb: u32) -> Result<(), String> {
    let colorization = 0xFF00_0000 | (rgb & 0x00FF_FFFF);
    let abgr = 0xFF00_0000 | ((rgb & 0xFF) << 16) | (rgb & 0x00FF_00) | ((rgb >> 16) & 0xFF);
    let a = set_dword(DWM, w!("ColorizationColor"), colorization);
    let b = set_dword(DWM, w!("AccentColor"), abgr);
    if a || b {
        broadcast();
        Ok(())
    } else {
        Err("تعذّر تغيير لون التمييز — ويندوز منع التعديل.".into())
    }
}

/// The file Finish Island reads, so both apps share one accent and one light/dark.
pub fn shared_path() -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    std::path::PathBuf::from(base).join("ThemeStudio").join("theme.json")
}

pub fn write_shared(s: &State) -> Result<(), String> {
    let p = shared_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let json = serde_json::json!({
        "appLight": s.app_light,
        "systemLight": s.system_light,
        "transparency": s.transparency,
        "accent": format!("#{:06X}", s.accent),
        "updatedBy": "theme-studio",
    });
    std::fs::write(&p, serde_json::to_vec_pretty(&json).unwrap_or_default())
        .map_err(|e| format!("تعذّر حفظ ملف المشاركة: {e}"))
}
