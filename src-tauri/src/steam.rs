//! 설치된 Steam 게임 폴더 찾기 (읽기만 한다).
use std::path::{Path, PathBuf};
#[cfg(windows)]
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

pub struct Game {
    pub name: String,
    pub dir: PathBuf,
    pub icon: Option<String>,
}

/// Steam 이 로컬에 받아 둔 작은 아이콘 (40자 해시 이름의 .jpg). 네트워크는 쓰지 않는다.
fn icon_of(root: &Path, appid: &str) -> Option<String> {
    use base64::Engine;
    let dir = root.join("appcache").join("librarycache").join(appid);
    for f in std::fs::read_dir(dir).ok()?.flatten() {
        let p = f.path();
        let stem = p.file_stem()?.to_string_lossy().into_owned();
        let is_icon = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg"))
            && stem.len() == 40
            && stem.chars().all(|c| c.is_ascii_hexdigit());
        if is_icon {
            let bytes = std::fs::read(&p).ok().filter(|b| b.len() < 64 * 1024)?;
            return Some(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)));
        }
    }
    None
}

pub struct Scan {
    pub steam_exe: Option<PathBuf>,
    pub games: Vec<Game>,
}

#[cfg(target_os = "macos")]
fn steam_root() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/Steam")).filter(|p| p.exists())
}

#[cfg(windows)]
fn steam_root() -> Option<PathBuf> {
    let reg = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Valve\Steam")
        .and_then(|k| k.get_value::<String, _>("SteamPath"))
        .ok()
        .map(|s| PathBuf::from(s.replace('/', "\\")));
    reg.filter(|p| p.exists())
        .or_else(|| Some(PathBuf::from(r"C:\Program Files (x86)\Steam")).filter(|p| p.exists()))
}

/// `"key"   "value"` 한 줄을 읽는다 (VDF 의 \\ 이스케이프 포함).
fn kv(line: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = line.trim().split('"').collect();
    if parts.len() < 5 {
        return None;
    }
    Some((parts[1].to_string(), parts[3].replace("\\\\", "\\")))
}

fn library_dirs(root: &Path) -> Vec<PathBuf> {
    let mut libs = vec![root.to_path_buf()];
    if let Ok(text) = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
        for (k, v) in text.lines().filter_map(kv) {
            if k == "path" {
                let p = PathBuf::from(v);
                if !libs.iter().any(|l| l.eq_ignore_ascii_case_path(&p)) {
                    libs.push(p);
                }
            }
        }
    }
    libs
}

trait PathEq {
    fn eq_ignore_ascii_case_path(&self, other: &Path) -> bool;
}
impl PathEq for PathBuf {
    fn eq_ignore_ascii_case_path(&self, other: &Path) -> bool {
        self.to_string_lossy().eq_ignore_ascii_case(&other.to_string_lossy())
    }
}

pub fn scan() -> Option<Scan> {
    let root = steam_root()?;
    let mut games = Vec::new();
    for lib in library_dirs(&root) {
        let apps = lib.join("steamapps");
        let Ok(rd) = std::fs::read_dir(&apps) else { continue };
        for f in rd.flatten() {
            let fname = f.file_name().to_string_lossy().into_owned();
            if !(fname.starts_with("appmanifest_") && fname.ends_with(".acf")) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(f.path()) else { continue };
            let (mut name, mut installdir) = (String::new(), String::new());
            for (k, v) in text.lines().filter_map(kv) {
                match k.as_str() {
                    "name" if name.is_empty() => name = v,
                    "installdir" if installdir.is_empty() => installdir = v,
                    _ => {}
                }
            }
            let dir = apps.join("common").join(&installdir);
            // 런타임/공용 재배포 패키지는 게임이 아니므로 제외.
            if installdir.is_empty() || name.starts_with("Steamworks") || !dir.is_dir() {
                continue;
            }
            let appid = fname.trim_start_matches("appmanifest_").trim_end_matches(".acf");
            let icon = icon_of(&root, appid);
            games.push(Game { name, dir, icon });
        }
    }
    games.sort_by_key(|g| g.name.to_lowercase());
    #[cfg(target_os = "macos")]
    let steam_exe = Some(PathBuf::from("/Applications/Steam.app/Contents/MacOS/steam_osx")).filter(|p| p.exists());
    #[cfg(windows)]
    let steam_exe = Some(root.join("steam.exe")).filter(|p| p.exists());
    Some(Scan { steam_exe, games })
}

#[cfg(test)]
mod tests {
    use super::kv;

    #[test]
    fn parses_vdf_lines() {
        assert_eq!(kv("\t\t\"path\"\t\t\"D:\\\\SteamLibrary\""), Some(("path".into(), "D:\\SteamLibrary".into())));
        assert_eq!(kv("\"name\"   \"Half-Life 2\""), Some(("name".into(), "Half-Life 2".into())));
        assert_eq!(kv("\t{"), None);
        assert_eq!(kv("\"apps\""), None);
    }
}
