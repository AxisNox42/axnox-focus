//! exe / ico 파일에서 아이콘을 읽어 PNG data URL 로 만든다 (로컬 파일만 읽는다).
//! macOS: 앱(.app)의 .icns 를 sips 로 PNG 로 바꾼다.
#[cfg(target_os = "macos")]
pub use mac::data_url;
#[cfg(windows)]
pub use win::data_url;

#[cfg(target_os = "macos")]
mod mac {
    use std::path::{Path, PathBuf};

    /// `path` 또는 그 위의 `.app`.
    fn bundle_of(path: &Path) -> Option<PathBuf> {
        path.ancestors().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("app"))).map(Path::to_path_buf)
    }

    fn icns_of(app: &Path) -> Option<PathBuf> {
        let res = app.join("Contents/Resources");
        let plist = std::fs::read_to_string(app.join("Contents/Info.plist")).ok();
        let named = plist.and_then(|x| {
            let tag = "<key>CFBundleIconFile</key>";
            let rest = &x[x.find(tag)? + tag.len()..];
            let rest = rest.trim_start().strip_prefix("<string>")?;
            Some(rest[..rest.find("</string>")?].trim().to_string())
        });
        if let Some(n) = named {
            let f = res.join(if n.ends_with(".icns") { n } else { format!("{n}.icns") });
            if f.is_file() {
                return Some(f);
            }
        }
        std::fs::read_dir(&res).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "icns"))
    }

    pub fn data_url(path: &Path) -> Option<String> {
        use base64::Engine;
        let icns = icns_of(&bundle_of(path)?)?;
        let out = std::env::temp_dir().join(format!("axnox-focus-icon-{}.png", std::process::id()));
        let ok = std::process::Command::new("/usr/bin/sips")
            .args(["-s", "format", "png", "-Z", "64"])
            .arg(&icns)
            .arg("--out")
            .arg(&out)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        let bytes = ok.then(|| std::fs::read(&out).ok()).flatten();
        let _ = std::fs::remove_file(&out);
        Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes?)))
    }
}

#[cfg(windows)]
mod win {
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::UI::Shell::ExtractIconExW;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

pub fn data_url(path: &Path) -> Option<String> {
    use base64::Engine;
    let (w, h, rgba) = extract(path)?;
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().ok()?.write_image_data(&rgba).ok()?;
    }
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(out)))
}

fn extract(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
    let mut large = HICON::default();
    // SAFETY: 널로 끝나는 UTF-16 경로와 유효한 출력 포인터를 넘기고, 얻은 핸들은 아래에서 모두 해제한다.
    unsafe {
        if ExtractIconExW(PCWSTR(wide.as_ptr()), 0, Some(&mut large), None, 1) == 0 || large.is_invalid() {
            return None;
        }
        let mut info = ICONINFO::default();
        let result = (|| {
            GetIconInfo(large, &mut info).ok()?;
            let mut bm = BITMAP::default();
            if GetObjectW(HGDIOBJ(info.hbmColor.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _)) == 0 {
                return None;
            }
            let (w, h) = (bm.bmWidth as u32, bm.bmHeight as u32);
            if w == 0 || h == 0 || w > 256 || h > 256 {
                return None;
            }
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // 위에서 아래로
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            };
            let mut buf = vec![0u8; (w * h * 4) as usize];
            let dc = GetDC(None);
            let lines = GetDIBits(dc, info.hbmColor, 0, h, Some(buf.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS);
            ReleaseDC(None, dc);
            if lines == 0 {
                return None;
            }
            // BGRA → RGBA. 알파가 전부 0 이면(오래된 아이콘) 불투명으로 취급.
            let opaque = buf.chunks_exact(4).all(|p| p[3] == 0);
            for p in buf.chunks_exact_mut(4) {
                p.swap(0, 2);
                if opaque {
                    p[3] = 255;
                }
            }
            Some((w, h, buf))
        })();
        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
        }
        if !info.hbmMask.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
        }
        let _ = DestroyIcon(large);
        result
    }
}
}
