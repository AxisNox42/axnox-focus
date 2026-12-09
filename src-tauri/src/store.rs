//! 로컬 JSON 저장과 앱 공유 상태. 외부로 보내는 것은 없다.
use crate::stats::Stats;
use crate::timer::Schedule;
use crate::ui::PopupPayload;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{mpsc::Sender, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Clone)]
pub struct BlockEntry {
    pub id: String,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub sha256: String,
    /// "exe" | "folder" (폴더는 그 안에서 실행된 모든 프로그램을 차단)
    #[serde(default = "default_kind")]
    pub kind: String,
    /// 작은 아이콘 (data URL). Steam 라이브러리 캐시에서 가져온다.
    #[serde(default)]
    pub icon: Option<String>,
}

fn default_kind() -> String {
    "exe".into()
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Config {
    pub blocklist: Vec<BlockEntry>,
    pub schedules: Vec<Schedule>,
    pub autostart_initialized: bool,
    pub holidays: crate::holidays::HolidayCfg,
    pub settings: Settings,
    /// 이미 알림을 줬거나 처음부터 있던 게임 경로 (새 게임 알림용)
    pub known_games: Vec<String>,
    pub games_seeded: bool,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    /// 차단이 시작될 때 이미 켜져 있던 게임을 끄기 전에 기다려 주는 시간(분). 0 이면 바로 종료.
    pub grace_minutes: u32,
    pub new_game_alerts: bool,
    /// 작업 관리자 종료/일시정지 방지 + 강제 종료돼도 다시 실행 (다시 실행하면 적용)
    pub protect_process: bool,
    /// 화면(메인 창) 글자·UI 크기, 퍼센트
    pub font_scale: u32,
    /// 알림 창(HUD) 크기, 퍼센트
    pub hud_scale: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { grace_minutes: 20, new_game_alerts: true, protect_process: true, font_scale: 100, hud_scale: 100 }
    }
}

pub struct AppState {
    pub dir: PathBuf,
    pub config: Mutex<Config>,
    pub stats: Mutex<Stats>,
    pub popup: Mutex<Option<PopupPayload>>,
    pub last_popup: Mutex<Option<Instant>>,
    /// 감시 스레드를 깨운다 (설정이 바뀌었을 때).
    pub wake: Mutex<Sender<()>>,
    /// 종료 확인 창을 연 시각 (차단 중 30초 대기 확인용)
    pub quit_requested: Mutex<Option<Instant>>,
    /// 새로 발견돼 사용자의 선택을 기다리는 게임
    pub pending_games: Mutex<Vec<crate::games::Candidate>>,
}

impl AppState {
    pub fn is_blocking(&self) -> bool {
        let cfg = self.config.lock().unwrap();
        crate::timer::status(&cfg.schedules, chrono::Local::now().naive_local(), &cfg.holidays.set()).blocking
    }

    pub fn save_config(&self) {
        save(&self.dir.join("config.json"), &*self.config.lock().unwrap());
    }
    pub fn save_stats(&self) {
        save(&self.dir.join("stats.json"), &*self.stats.lock().unwrap());
    }
    pub fn wake_watcher(&self) {
        let _ = self.wake.lock().unwrap().send(());
    }
}

fn read_parse<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// 본 파일 → 백업 순으로 읽는다. 읽을 수 없는 파일은 지우지 않고 따로 보관해서,
/// 앱을 업데이트하거나 파일이 깨져도 저장된 설정이 조용히 사라지지 않게 한다.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    if let Some(v) = read_parse(path) {
        return v;
    }
    if path.exists() {
        let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = std::fs::rename(path, path.with_extension(format!("corrupt-{ts}.json")));
    }
    read_parse(&path.with_extension("json.bak")).unwrap_or_default()
}

/// 임시 파일에 쓴 뒤 교체해서 쓰다 끊겨도 파일이 깨지지 않게 한다.
/// 덮어쓰기 전에 직전 정상 파일을 `.bak` 로 남긴다.
pub fn save<T: Serialize>(path: &Path, value: &T) {
    let Ok(bytes) = serde_json::to_vec_pretty(value) else { return };
    if path.exists() && std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).is_some() {
        let _ = std::fs::copy(path, path.with_extension("json.bak"));
    }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, bytes).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

pub fn new_id() -> String {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{:x}", n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrupt_file_is_kept_and_backup_restored() {
        let dir = std::env::temp_dir().join(format!("axnox-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("config.json");

        let mut c = Config::default();
        c.autostart_initialized = true;
        save(&p, &c); // 첫 저장
        save(&p, &c); // 두 번째 저장 때 .bak 이 만들어진다
        std::fs::write(&p, b"{ broken").unwrap();

        let loaded: Config = load(&p);
        assert!(loaded.autostart_initialized, "백업에서 복구");
        let kept = std::fs::read_dir(&dir).unwrap().flatten().any(|f| f.file_name().to_string_lossy().contains("corrupt"));
        assert!(kept, "깨진 파일은 지우지 않고 보관");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_config_without_new_fields_loads() {
        let old = r#"{"blocklist":[{"id":"a","name":"x","path":"C:/x.exe","size":1,"sha256":"ab"}],"schedules":[]}"#;
        let c: Config = serde_json::from_str(old).unwrap();
        assert_eq!(c.blocklist[0].kind, "exe");
        assert!(c.blocklist[0].icon.is_none());
    }
}
