//! 차단 대상 판별 (경로 + 파일 해시). 프로세스 내부에는 접근하지 않는다.
use crate::store::BlockEntry;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

pub fn norm(p: &Path) -> String {
    p.to_string_lossy()
        .trim_start_matches(r"\\?\")
        .replace('/', "\\")
        .to_lowercase()
}

/// macOS: an app bundle, or a file anyone may run (games in Steam folders ship like that).
pub fn is_mac_program(p: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::PermissionsExt;
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")) && p.join("Contents/MacOS").is_dir() {
            return true;
        }
        std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = p;
        false
    }
}

pub fn hash_file(path: &Path) -> std::io::Result<(u64, String)> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut size = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        size += n as u64;
    }
    Ok((size, h.finalize().iter().map(|b| format!("{:02x}", b)).collect()))
}

fn is_system_path(n: &str) -> bool {
    if cfg!(target_os = "macos") {
        // `norm` turns / into \
        return ["\\system\\", "\\usr\\", "\\library\\apple\\", "\\sbin\\", "\\bin\\"].iter().any(|p| n.starts_with(p));
    }
    let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    n.starts_with(&format!("{}\\", win))
}

/// 경로별 (크기, 해시) 캐시. 같은 exe 를 매 주기마다 다시 해시하지 않기 위함.
#[derive(Default)]
pub struct Matcher {
    cache: HashMap<PathBuf, (u64, Option<String>)>,
}

impl Matcher {
    pub fn clear(&mut self) {
        self.cache.clear();
    }

    /// 일치하는 차단 항목의 인덱스.
    pub fn find(&mut self, entries: &[BlockEntry], exe: &Path) -> Option<usize> {
        let n = norm(exe);
        if is_system_path(&n) {
            return None;
        }
        let hit = entries.iter().position(|e| {
            let ep = norm(Path::new(&e.path));
            if e.kind == "folder" {
                n.starts_with(&format!("{}\\", ep.trim_end_matches('\\')))
            } else {
                ep == n
            }
        });
        if hit.is_some() {
            return hit;
        }
        // 이름을 바꾸거나 다른 곳에 복사한 경우: 크기가 같은 것만 해시 비교.
        let size = match self.cache.get(exe) {
            Some((s, _)) => *s,
            None => {
                if self.cache.len() > 2000 {
                    self.cache.clear();
                }
                let s = std::fs::metadata(exe).map(|m| m.len()).unwrap_or(0);
                self.cache.insert(exe.to_path_buf(), (s, None));
                s
            }
        };
        if size == 0 || !entries.iter().any(|e| e.kind != "folder" && e.size == size) {
            return None;
        }
        let hash = {
            let slot = self.cache.get_mut(exe)?;
            if slot.1.is_none() {
                slot.1 = Some(hash_file(exe).map(|(_, h)| h).unwrap_or_default());
            }
            slot.1.clone().unwrap_or_default()
        };
        entries.iter().position(|e| e.kind != "folder" && e.size == size && e.sha256 == hash)
    }
}
