// In-app updates, the same manifest pipeline Finish Island uses: latest.yml on the release,
// with version, size and sha512. The download is hashed before it is ever run.
use std::process::Command;

pub struct Release {
    pub version: String,
    pub url: String,
    pub sha512: String,
    pub size: u64,
}

const MANIFEST: &str = "https://github.com/ahmedgared/theme-studio/releases/latest/download/latest.yml";

fn curl(url: &str, out: Option<&std::path::Path>) -> Result<String, String> {
    let mut c = Command::new("curl.exe");
    c.args(["-sL", "--max-time", "60", url]);
    if let Some(p) = out {
        c.arg("-o").arg(p);
    }
    let o = c.output().map_err(|e| format!("تعذّر تشغيل curl: {e}"))?;
    if !o.status.success() {
        return Err("تعذّر الوصول لخدمة التحديث — تحقّق من الاتصال.".into());
    }
    Ok(String::from_utf8_lossy(&o.stdout).to_string())
}

pub fn current() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

fn newer(a: &str, b: &str) -> bool {
    let p = |s: &str| -> Vec<u32> { s.split('.').filter_map(|x| x.parse().ok()).collect() };
    let (x, y) = (p(a), p(b));
    for i in 0..x.len().max(y.len()) {
        let (xi, yi) = (*x.get(i).unwrap_or(&0), *y.get(i).unwrap_or(&0));
        if xi != yi {
            return xi > yi;
        }
    }
    false
}

pub fn check() -> Result<Option<Release>, String> {
    let text = curl(MANIFEST, None)?;
    let mut version = String::new();
    let mut sha512 = String::new();
    let mut size = 0u64;
    let mut file = String::new();
    for line in text.lines() {
        let l = line.trim();
        if let Some(v) = l.strip_prefix("version:") {
            version = v.trim().to_string();
        } else if let Some(v) = l.strip_prefix("- url:") {
            file = v.trim().to_string();
        } else if let Some(v) = l.strip_prefix("sha512:") {
            if sha512.is_empty() {
                sha512 = v.trim().to_string();
            }
        } else if let Some(v) = l.strip_prefix("size:") {
            size = v.trim().parse().unwrap_or(0);
        }
    }
    if version.is_empty() || sha512.is_empty() || file.is_empty() {
        return Err("ملف التحديث مش مفهوم — مش هحاول تنزيل حاجة مش متأكد منها.".into());
    }
    if !newer(&version, &current()) {
        return Ok(None);
    }
    let url = format!("https://github.com/ahmedgared/theme-studio/releases/download/v{version}/{file}");
    Ok(Some(Release { version, url, sha512, size }))
}

pub fn install(rel: &Release) -> Result<String, String> {
    use sha2::{Digest, Sha512};
    let tmp = std::env::temp_dir().join(format!("Theme-Studio-Setup-{}.exe", rel.version));
    curl(&rel.url, Some(&tmp))?;
    let bytes = std::fs::read(&tmp).map_err(|e| format!("تعذّر قراءة الملف المنزّل: {e}"))?;
    if rel.size > 0 && bytes.len() as u64 != rel.size {
        return Err(format!("حجم الملف المنزّل مش مطابق للمانيفست ({} بدل {}).", bytes.len(), rel.size));
    }
    let mut h = Sha512::new();
    h.update(&bytes);
    let got = base64(&h.finalize());
    if got != rel.sha512 {
        let _ = std::fs::remove_file(&tmp);
        return Err("بصمة الملف المنزّل مش مطابقة للمانيفست — اتلغى التثبيت.".into());
    }
    Command::new(&tmp).arg("/S").spawn().map_err(|e| format!("تعذّر تشغيل المثبّت: {e}"))?;
    Ok(format!("جاري تثبيت {}. التطبيق هيتقفل ويفتح بالنسخة الجديدة.", rel.version))
}

fn base64(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}
