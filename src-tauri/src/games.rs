//! 설치된 게임/런처 찾기. Steam, Epic, GOG, 윈도우 설치 목록(레지스트리), 흔한 게임 폴더를 읽기만 한다.
use crate::blocker::norm;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use winreg::{
    enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
    RegKey,
};

#[derive(Clone)]
pub struct Candidate {
    pub group: String,
    pub name: String,
    /// 폴더(kind == "folder") 또는 exe(kind == "exe") 경로
    pub path: PathBuf,
    pub kind: &'static str,
    pub launcher: bool,
    pub icon: Option<String>,
}

/// 이 이름의 폴더는 게임이 아니라 게임들이 들어 있는 상위 폴더라서 통째로 차단하면 안 된다.
const CONTAINERS: &[&str] = &[
    "program files", "program files (x86)", "windows", "users", "programdata", "riot games", "epic games", "nexon", "ncsoft",
    "blizzard", "ea games", "electronic arts", "gog games", "games", "library", "ubisoft", "common", "steamapps", "appdata",
    "applications", "application support", "volumes", "system",
];

/// 안티치트/공용 런타임 등 건드리면 안 되거나 게임이 아닌 것.
const SKIP_NAMES: &[&str] = &[
    "vanguard", "easyanticheat", "easy anti-cheat", "battleye", "xigncode", "nprotect", "gameguard", "unreal engine",
    "epic online services", "redistributable", "directx", "visual c++", "webview", "steamworks", "crashpad", "uninstall",
];

const LAUNCHER_TOKENS: &[&str] = &[
    "launcher", "riot client", "battle.net", "galaxy", "ubisoft connect", "ea app", "origin", "nexonplug", "nexon plug", "steam client",
];

/// (게시자/이름에 들어 있는 글자, 표시할 그룹)
const PUBLISHERS: &[(&str, &str)] = &[
    ("riot games", "Riot Games"),
    ("blizzard", "Blizzard"),
    ("activision", "Activision"),
    ("nexon", "Nexon"),
    ("ncsoft", "NCSOFT"),
    ("smilegate", "Smilegate"),
    ("epic games", "Epic Games"),
    ("electronic arts", "EA"),
    ("ubisoft", "Ubisoft"),
    ("gog.com", "GOG"),
    ("gog sp", "GOG"),
    ("kakao games", "Kakao Games"),
    ("netmarble", "Netmarble"),
    ("krafton", "Krafton"),
    ("pubg", "Krafton"),
    ("mihoyo", "HoYoverse"),
    ("hoyoverse", "HoYoverse"),
    ("cognosphere", "HoYoverse"),
    ("pearl abyss", "Pearl Abyss"),
    ("wargaming", "Wargaming"),
    ("bethesda", "Bethesda"),
    ("rockstar", "Rockstar"),
    ("com2us", "Com2uS"),
    ("wemade", "Wemade"),
    ("shift up", "Shift Up"),
    ("garena", "Garena"),
];

/// (드라이브/Program Files 기준 상대 폴더, 그룹) — 바로 아래 폴더 하나하나를 게임 후보로 본다.
#[cfg_attr(not(windows), allow(dead_code))]
const ROOTS: &[(&str, &str)] = &[
    ("Riot Games", "Riot Games"),
    ("Nexon", "Nexon"),
    ("Nexon\\Library", "Nexon"),
    ("NEXON", "Nexon"),
    ("NCSOFT", "NCSOFT"),
    ("Smilegate", "Smilegate"),
    ("Epic Games", "Epic Games"),
    ("EA Games", "EA"),
    ("Electronic Arts", "EA"),
    ("Ubisoft\\Ubisoft Game Launcher\\games", "Ubisoft"),
    ("GOG Games", "GOG"),
    ("Games", "기타"),
];

/// 드라이브 루트나 "Program Files" 같은 큰 폴더를 실수로 차단하지 않게 한다.
pub fn is_safe_dir(p: &Path) -> bool {
    if !p.is_dir() {
        return false;
    }
    let n = norm(p);
    let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    if n == win || n.starts_with(&format!("{win}\\")) {
        return false;
    }
    let last = p.file_name().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    // 드라이브 루트는 file_name 이 없다.
    !last.is_empty() && !CONTAINERS.contains(&last.as_str())
}

fn skipped(name: &str) -> bool {
    let l = name.to_lowercase();
    SKIP_NAMES.iter().any(|t| l.contains(t))
}

fn is_launcher(name: &str) -> bool {
    let l = name.to_lowercase();
    LAUNCHER_TOKENS.iter().any(|t| l.contains(t))
}

/// 폴더 안(얕은 깊이)에 exe 가 하나라도 있는지.
#[cfg_attr(not(windows), allow(dead_code))]
fn has_exe(dir: &Path, depth: u32, budget: &mut u32) -> bool {
    let Ok(rd) = std::fs::read_dir(dir) else { return false };
    let mut subs = Vec::new();
    for f in rd.flatten() {
        if *budget == 0 {
            return false;
        }
        *budget -= 1;
        let p = f.path();
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) || crate::blocker::is_mac_program(&p) {
            return true;
        }
        if depth > 0 && p.is_dir() {
            subs.push(p);
        }
    }
    subs.into_iter().any(|s| has_exe(&s, depth - 1, budget))
}

/// 아이콘으로 쓸 대표 exe: 폴더 이름과 비슷한 것 → 가장 큰 것 (uninstall/crash/setup 제외).
fn main_exe(dir: &Path) -> Option<PathBuf> {
    let folder = dir.file_name()?.to_string_lossy().to_lowercase().replace(' ', "");
    let mut exes: Vec<(PathBuf, u64)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|f| f.path().extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")))
        .filter(|f| {
            let n = f.file_name().to_string_lossy().to_lowercase();
            !["unins", "crash", "setup", "redist", "vc_", "dxsetup", "helper", "report"].iter().any(|t| n.contains(t))
        })
        .map(|f| (f.path(), f.metadata().map(|m| m.len()).unwrap_or(0)))
        .collect();
    if exes.is_empty() {
        return None;
    }
    exes.sort_by_key(|e| std::cmp::Reverse(e.1));
    exes.iter()
        .find(|(p, _)| {
            let s = p.file_stem().map(|s| s.to_string_lossy().to_lowercase().replace(' ', "")).unwrap_or_default();
            !s.is_empty() && (folder.contains(&s) || s.contains(&folder))
        })
        .or(exes.first())
        .map(|(p, _)| p.clone())
}

/// "\"C:\\a\\b.exe\",0" 형태의 DisplayIcon 에서 경로만 꺼낸다.
#[cfg_attr(not(windows), allow(dead_code))]
fn icon_path(raw: &str) -> Option<PathBuf> {
    let s = raw.trim().trim_start_matches('"');
    let s = match s.find('"') {
        Some(i) => &s[..i],
        None => match s.rfind(',') {
            Some(i) if s[i + 1..].trim().trim_start_matches('-').chars().all(|c| c.is_ascii_digit()) => &s[..i],
            _ => s,
        },
    };
    let p = PathBuf::from(s);
    p.exists().then_some(p)
}

fn group_of(publisher: &str, name: &str) -> Option<&'static str> {
    let (p, n) = (publisher.to_lowercase(), name.to_lowercase());
    PUBLISHERS.iter().find(|(t, _)| p.contains(t) || n.contains("battle.net") && *t == "blizzard").map(|(_, g)| *g)
}

fn push(out: &mut Vec<Candidate>, seen: &mut HashSet<String>, mut c: Candidate) {
    if c.kind == "folder" && !is_safe_dir(&c.path) {
        return;
    }
    c.name = c.name.trim().to_string();
    if skipped(&c.name) || !seen.insert(norm(&c.path)) {
        return;
    }
    if c.icon.is_none() {
        let src = if c.kind == "folder" { main_exe(&c.path) } else { Some(c.path.clone()) };
        c.icon = src.and_then(|p| crate::icon::data_url(&p));
    }
    out.push(c);
}

#[cfg(windows)]
fn registry(out: &mut Vec<Candidate>, seen: &mut HashSet<String>) {
    let roots = [
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];
    for (hive, path) in roots {
        let Ok(key) = RegKey::predef(hive).open_subkey(path) else { continue };
        for sub in key.enum_keys().flatten() {
            let Ok(k) = key.open_subkey(&sub) else { continue };
            let name: String = k.get_value("DisplayName").unwrap_or_default();
            let publisher: String = k.get_value("Publisher").unwrap_or_default();
            let Some(group) = group_of(&publisher, &name) else { continue };
            let loc: String = k.get_value("InstallLocation").unwrap_or_default();
            let icon_raw: String = k.get_value("DisplayIcon").unwrap_or_default();
            let icon_exe = icon_path(&icon_raw);
            let mut dir = PathBuf::from(loc.trim().trim_matches('"').trim_end_matches('\\'));
            if loc.trim().is_empty() || !dir.is_dir() {
                match icon_exe.as_ref().and_then(|p| p.parent()) {
                    Some(parent) => dir = parent.to_path_buf(),
                    None => continue,
                }
            }
            let icon = icon_exe
                .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("ico")))
                .and_then(|p| crate::icon::data_url(&p));
            let launcher = is_launcher(&name);
            push(out, seen, Candidate { group: group.into(), name, path: dir, kind: "folder", launcher, icon });
        }
    }
}

#[cfg(windows)]
fn epic(out: &mut Vec<Candidate>, seen: &mut HashSet<String>) {
    let pd = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    let dir = Path::new(&pd).join(r"Epic\EpicGamesLauncher\Data\Manifests");
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for f in rd.flatten() {
        if f.path().extension().is_none_or(|e| e != "item") {
            continue;
        }
        let Some(v) = std::fs::read(f.path()).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else { continue };
        let name = v["DisplayName"].as_str().unwrap_or_default().to_string();
        let loc = v["InstallLocation"].as_str().unwrap_or_default();
        if name.is_empty() || loc.is_empty() {
            continue;
        }
        let dir = PathBuf::from(loc);
        let icon = v["LaunchExecutable"].as_str().and_then(|e| crate::icon::data_url(&dir.join(e)));
        push(out, seen, Candidate { group: "Epic Games".into(), name, path: dir, kind: "folder", launcher: false, icon });
    }
}

#[cfg(windows)]
fn gog(out: &mut Vec<Candidate>, seen: &mut HashSet<String>) {
    let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\WOW6432Node\GOG.com\Games") else { return };
    for sub in key.enum_keys().flatten() {
        let Ok(k) = key.open_subkey(&sub) else { continue };
        let name: String = k.get_value("gameName").unwrap_or_default();
        let path: String = k.get_value("path").unwrap_or_default();
        let exe: String = k.get_value("exe").unwrap_or_default();
        if name.is_empty() || path.is_empty() {
            continue;
        }
        let icon = crate::icon::data_url(Path::new(&exe));
        push(out, seen, Candidate { group: "GOG".into(), name, path: PathBuf::from(path), kind: "folder", launcher: false, icon });
    }
}

#[cfg(windows)]
fn fixed_roots() -> Vec<PathBuf> {
    let mut v = Vec::new();
    for d in b'C'..=b'Z' {
        let drive = PathBuf::from(format!("{}:\\", d as char));
        if !drive.exists() {
            continue;
        }
        for (rel, _) in ROOTS {
            v.push(drive.join(rel));
            v.push(drive.join("Program Files").join(rel));
            v.push(drive.join("Program Files (x86)").join(rel));
        }
    }
    v
}

/// 흔한 게임 폴더 바로 아래 폴더들을 후보로 본다 (exe 가 들어 있는 것만).
#[cfg(windows)]
fn common_roots(out: &mut Vec<Candidate>, seen: &mut HashSet<String>) {
    for root in fixed_roots() {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        let rel_group = ROOTS
            .iter()
            .find(|(rel, _)| root.to_string_lossy().to_lowercase().ends_with(&rel.to_lowercase()))
            .map(|(_, g)| *g)
            .unwrap_or("기타");
        for f in rd.flatten() {
            let p = f.path();
            let name = f.file_name().to_string_lossy().into_owned();
            if !p.is_dir() || CONTAINERS.contains(&name.to_lowercase().as_str()) {
                continue;
            }
            if !has_exe(&p, 3, &mut 600) {
                continue;
            }
            let launcher = is_launcher(&name);
            push(out, seen, Candidate { group: rel_group.into(), name, path: p, kind: "folder", launcher, icon: None });
        }
    }
}

pub fn scan_all() -> Vec<Candidate> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    if let Some(s) = crate::steam::scan() {
        for g in s.games {
            push(&mut out, &mut seen, Candidate { group: "Steam".into(), name: g.name, path: g.dir, kind: "folder", launcher: false, icon: g.icon });
        }
        if let Some(exe) = s.steam_exe {
            push(&mut out, &mut seen, Candidate {
                group: "Steam".into(),
                name: "Steam 클라이언트".into(),
                icon: crate::icon::data_url(&exe),
                path: exe,
                kind: "exe",
                launcher: true,
            });
        }
    }
    #[cfg(windows)]
    {
        epic(&mut out, &mut seen);
        gog(&mut out, &mut seen);
        registry(&mut out, &mut seen);
        common_roots(&mut out, &mut seen);
    }
    #[cfg(target_os = "macos")]
    mac_apps(&mut out, &mut seen);
    out
}

/// macOS: apps in /Applications and ~/Applications that call themselves games
/// (`LSApplicationCategoryType` …-games) or come from a game publisher, plus game launchers.
#[cfg(target_os = "macos")]
fn mac_apps(out: &mut Vec<Candidate>, seen: &mut HashSet<String>) {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    for root in [PathBuf::from("/Applications"), home.join("Applications")] {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for f in rd.flatten() {
            let p = f.path();
            if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")) {
                continue;
            }
            let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            if skipped(&name) {
                continue;
            }
            let plist = std::fs::read_to_string(p.join("Contents/Info.plist")).unwrap_or_default().to_lowercase();
            let launcher = is_launcher(&name) || name.eq_ignore_ascii_case("steam");
            let game = plist.contains("public.app-category.") && plist.contains("-games");
            let group = group_of(&plist, &name);
            if !(game || launcher || group.is_some()) {
                continue;
            }
            let icon = crate::icon::data_url(&p);
            let group = group.unwrap_or(if launcher { "런처" } else { "Mac 게임" }).to_string();
            push(out, seen, Candidate { group, name, path: p, kind: "folder", launcher, icon });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_broad_folders() {
        assert!(!is_safe_dir(Path::new(r"C:\")));
        assert!(!is_safe_dir(Path::new(r"C:\Program Files")));
        assert!(!is_safe_dir(Path::new(r"C:\Windows")));
    }

    #[test]
    fn parses_display_icon() {
        assert_eq!(icon_path("\"C:\\nonexistent\\a.exe\",0"), None);
        assert_eq!(group_of("Riot Games, Inc.", "VALORANT"), Some("Riot Games"));
        assert_eq!(group_of("Blizzard Entertainment", "Overwatch"), Some("Blizzard"));
        assert_eq!(group_of("Random Co", "Notepad"), None);
        assert!(skipped("Riot Vanguard"));
        assert!(is_launcher("Riot Client"));
    }
}

#[cfg(test)]
mod scan_demo {
    /// 실제 PC 스캔 확인용: cargo test --lib scan_demo -- --ignored --nocapture
    #[test]
    #[ignore]
    fn print_scan() {
        for c in super::scan_all() {
            println!("[{}] {}{} | {} | icon={}", c.group, c.name, if c.launcher { " (런처)" } else { "" }, c.path.display(), c.icon.is_some());
        }
    }
}
