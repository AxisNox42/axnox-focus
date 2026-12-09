//! 프론트엔드가 부르는 명령들.
use crate::blocker::{hash_file, norm};
use crate::store::{new_id, AppState, BlockEntry};
use crate::timer::{self, Schedule};
use crate::ui::PopupPayload;
use chrono::{Duration, Local, TimeZone};
use serde::Serialize;
use std::path::Path;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

fn ms(dt: chrono::NaiveDateTime) -> Option<i64> {
    Local.from_local_datetime(&dt).single().map(|d| d.timestamp_millis())
}

#[derive(Serialize)]
pub struct RecentDto {
    name: String,
    ts_ms: i64,
}

#[derive(Serialize)]
pub struct StateDto {
    now_ms: i64,
    blocking: bool,
    started_ms: Option<i64>,
    ends_ms: Option<i64>,
    next_start_ms: Option<i64>,
    today_count: u32,
    yesterday_count: u32,
    blocked_minutes_today: u32,
    recent: Vec<RecentDto>,
    week: [u32; 7],
    top_week: Vec<(String, u32)>,
    has_schedules: bool,
    holiday_today: Option<String>,
}

#[tauri::command]
pub fn get_state(state: State<AppState>) -> StateDto {
    let now = Local::now().naive_local();
    let cfg = state.config.lock().unwrap();
    let hol = cfg.holidays.set();
    let st = timer::status(&cfg.schedules, now, &hol);
    let stats = state.stats.lock().unwrap();
    let today = now.date();
    StateDto {
        now_ms: Local::now().timestamp_millis(),
        blocking: st.blocking,
        started_ms: st.started_at.and_then(ms),
        ends_ms: st.ends_at.and_then(ms),
        next_start_ms: st.next_start.and_then(ms),
        today_count: stats.count_on(today),
        yesterday_count: stats.count_on(today - Duration::days(1)),
        blocked_minutes_today: timer::blocked_minutes_today(&cfg.schedules, now, &hol),
        holiday_today: cfg.holidays.name_on(today),
        recent: stats.recent(5).into_iter().map(|e| RecentDto { name: e.name.clone(), ts_ms: e.ts * 1000 }).collect(),
        week: stats.week(today),
        top_week: stats.top_week(5),
        has_schedules: cfg.schedules.iter().any(|s| s.enabled),
    }
}

#[derive(Serialize)]
pub struct BlockItem {
    id: String,
    name: String,
    path: String,
    hash_short: String,
    count: u32,
    exists: bool,
    icon: Option<String>,
}

#[tauri::command]
pub fn get_blocklist(state: State<AppState>) -> Vec<BlockItem> {
    let totals = state.stats.lock().unwrap().totals_by_id();
    let cfg = state.config.lock().unwrap();
    cfg.blocklist
        .iter()
        .map(|e| BlockItem {
            id: e.id.clone(),
            name: e.name.clone(),
            path: e.path.clone(),
            hash_short: if e.kind == "folder" {
                "폴더".into()
            } else {
                format!("{}…{}", &e.sha256[..4.min(e.sha256.len())], &e.sha256[e.sha256.len().saturating_sub(4)..])
            },
            count: totals.get(&e.id).copied().unwrap_or(0),
            exists: if e.kind == "folder" { has_exe(Path::new(&e.path), 6) } else { Path::new(&e.path).exists() },
            icon: e.icon.clone(),
        })
        .collect()
}

/// 폴더 항목은 폴더가 남아 있어도 실행 파일이 없으면 "없음"으로 본다.
/// (Steam 등은 게임을 지워도 세이브·모드·클라우드 설정 파일을 남긴다.)
fn has_exe(dir: &Path, depth: u32) -> bool {
    let Ok(rd) = std::fs::read_dir(dir) else { return false };
    let mut subdirs = Vec::new();
    for ent in rd.flatten() {
        let p = ent.path();
        match ent.file_type() {
            Ok(t) if t.is_dir() => subdirs.push(p),
            Ok(t) if t.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) => return true,
            Ok(t) if t.is_dir() && crate::blocker::is_mac_program(&p) => return true,
            _ => {}
        }
    }
    depth > 0 && subdirs.iter().any(|d| has_exe(d, depth - 1))
}

#[cfg(test)]
mod has_exe_tests {
    use super::has_exe;
    #[test]
    fn leftover_folder_without_exe_counts_as_missing() {
        let root = std::env::temp_dir().join(format!("focus-hasexe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("User")).unwrap();
        std::fs::write(root.join("User/data.sav"), b"x").unwrap();
        assert!(!has_exe(&root, 6));
        std::fs::create_dir_all(root.join("Game/Binaries/Win64")).unwrap();
        std::fs::write(root.join("Game/Binaries/Win64/Game.EXE"), b"x").unwrap();
        assert!(has_exe(&root, 6));
        assert!(!has_exe(&root.join("nope"), 6));
        std::fs::remove_dir_all(&root).unwrap();
    }
}

fn add_path(state: &AppState, path: &Path) -> Result<(), String> {
    // macOS: a program inside an app (from the running list) stands for the whole app
    let bundle = path.ancestors().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("app"))).map(Path::to_path_buf);
    let path = match bundle {
        Some(b) if cfg!(target_os = "macos") => b,
        _ => path.to_path_buf(),
    };
    let path = path.as_path();
    // macOS: an app is a folder (Name.app); block everything that runs from inside it
    if cfg!(target_os = "macos") && path.is_dir() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")) {
        let n = norm(path);
        if state.config.lock().unwrap().blocklist.iter().any(|e| norm(Path::new(&e.path)) == n) {
            return Err("이미 목록에 있어요.".into());
        }
        let entry = BlockEntry {
            id: new_id(),
            name: path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            path: path.to_string_lossy().into_owned(),
            size: 0,
            sha256: String::new(),
            kind: "folder".into(),
            icon: crate::icon::data_url(path),
        };
        state.config.lock().unwrap().blocklist.push(entry);
        state.save_config();
        state.wake_watcher();
        return Ok(());
    }
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return Err("exe 파일만 추가할 수 있어요.".into());
    }
    let n = norm(path);
    if state.config.lock().unwrap().blocklist.iter().any(|e| norm(Path::new(&e.path)) == n) {
        return Err("이미 목록에 있어요.".into());
    }
    let (size, sha256) = hash_file(path).map_err(|e| format!("파일을 읽지 못했어요: {e}"))?;
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let entry = BlockEntry {
        id: new_id(),
        name,
        path: path.to_string_lossy().trim_start_matches(r"\\?\").to_string(),
        size,
        sha256,
        kind: "exe".into(),
        icon: None,
    };
    state.config.lock().unwrap().blocklist.push(entry);
    state.save_config();
    state.wake_watcher();
    Ok(())
}

/// 파일 선택 대화상자로 추가. 취소하면 false.
#[tauri::command]
pub async fn pick_exe(app: AppHandle, state: State<'_, AppState>) -> Result<bool, String> {
    let ext: &[&str] = if cfg!(target_os = "macos") { &["app"] } else { &["exe"] };
    let picked = app.dialog().file().add_filter(if cfg!(target_os = "macos") { "앱" } else { "실행 파일" }, ext).blocking_pick_file();
    let Some(fp) = picked else { return Ok(false) };
    let path = fp.into_path().map_err(|e| e.to_string())?;
    add_path(&state, &path)?;
    Ok(true)
}

#[tauri::command]
pub async fn add_exe(path: String, state: State<'_, AppState>) -> Result<(), String> {
    add_path(&state, Path::new(&path))
}

#[derive(Serialize)]
pub struct GameItem {
    group: String,
    name: String,
    path: String,
    /// "folder" | "exe"
    kind: String,
    launcher: bool,
    already: bool,
    icon: Option<String>,
}

fn is_listed(state: &AppState, path: &Path) -> bool {
    let n = norm(path);
    state.config.lock().unwrap().blocklist.iter().any(|e| norm(Path::new(&e.path)) == n)
}

/// 이 PC에 설치된 게임/런처 찾기 (Steam, Epic, GOG, 설치 목록, 흔한 게임 폴더).
#[tauri::command]
pub async fn scan_games(state: State<'_, AppState>) -> Result<Vec<GameItem>, String> {
    // 폴더를 훑고 아이콘을 읽는 작업이라 블로킹 스레드에서 한다.
    let found = tauri::async_runtime::spawn_blocking(crate::games::scan_all).await.map_err(|e| e.to_string())?;
    let mut items: Vec<GameItem> = found
        .into_iter()
        .map(|c| GameItem {
            already: is_listed(&state, &c.path),
            group: c.group,
            name: c.name,
            path: c.path.to_string_lossy().into_owned(),
            kind: c.kind.into(),
            launcher: c.launcher,
            icon: c.icon,
        })
        .collect();
    // Steam 을 맨 앞, 나머지는 그룹 이름순. 같은 그룹 안에서는 게임 → 런처, 이름순.
    items.sort_by_key(|i| (i.group != "Steam", i.group.to_lowercase(), i.launcher, i.name.to_lowercase()));
    Ok(items)
}

#[derive(serde::Deserialize)]
pub struct GamePick {
    name: String,
    path: String,
    kind: String,
    icon: Option<String>,
}

/// 고른 항목을 한꺼번에 추가. 새로 추가된 개수를 돌려준다.
#[tauri::command]
pub async fn add_games(items: Vec<GamePick>, state: State<'_, AppState>) -> Result<usize, String> {
    let mut added = 0;
    for it in items {
        let p = Path::new(&it.path);
        if is_listed(&state, p) {
            // 예전에 아이콘 없이 추가된 항목은 아이콘만 채워 준다.
            if let Some(ic) = it.icon {
                let n = norm(p);
                let mut cfg = state.config.lock().unwrap();
                if let Some(e) = cfg.blocklist.iter_mut().find(|e| norm(Path::new(&e.path)) == n && e.icon.is_none()) {
                    e.icon = Some(ic);
                }
            }
            continue;
        }
        if it.kind == "folder" {
            if !crate::games::is_safe_dir(p) {
                continue;
            }
            state.config.lock().unwrap().blocklist.push(BlockEntry {
                id: new_id(),
                name: it.name,
                path: it.path,
                size: 0,
                sha256: String::new(),
                kind: "folder".into(),
                icon: it.icon,
            });
            added += 1;
        } else if add_path(&state, p).is_ok() {
            if let Some(ic) = it.icon {
                if let Some(e) = state.config.lock().unwrap().blocklist.last_mut() {
                    e.icon = Some(ic);
                }
            }
            added += 1;
        }
    }
    state.save_config();
    state.wake_watcher();
    Ok(added)
}

#[tauri::command]
pub fn remove_exe(id: String, state: State<AppState>) {
    state.config.lock().unwrap().blocklist.retain(|e| e.id != id);
    state.save_config();
}

#[derive(Serialize)]
pub struct RunningItem {
    name: String,
    path: String,
}

/// 지금 실행 중인 프로그램 (경로를 아는 것만, 윈도우 시스템 폴더 제외).
#[tauri::command]
pub async fn list_running() -> Vec<RunningItem> {
    let Ok(mut sys) = System::new() else { return Vec::new() };
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
    );
    let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<RunningItem> = sys
        .processes()
        .values()
        .filter_map(|p| {
            let exe = p.exe()?;
            let n = norm(exe);
            if n.starts_with(&format!("{win}\\")) || !seen.insert(n) {
                return None;
            }
            Some(RunningItem {
                name: p.name().to_string_lossy().into_owned(),
                path: exe.to_string_lossy().trim_start_matches(r"\\?\").to_string(),
            })
        })
        .collect();
    out.sort_by_key(|r| r.name.to_lowercase());
    out
}

#[tauri::command]
pub fn get_schedules(state: State<AppState>) -> Vec<Schedule> {
    state.config.lock().unwrap().schedules.clone()
}

#[tauri::command]
pub fn save_schedule(mut schedule: Schedule, state: State<AppState>) -> Result<(), String> {
    schedule.days.sort_unstable();
    schedule.days.dedup();
    schedule.group = schedule.group.trim().chars().take(20).collect();
    if schedule.days.is_empty() || schedule.days.iter().any(|d| *d > 6) {
        return Err("요일을 하나 이상 골라주세요.".into());
    }
    if schedule.start >= 1440 || schedule.end >= 1440 || schedule.start == schedule.end {
        return Err("시작과 끝 시간이 같을 수 없어요.".into());
    }
    {
        let mut cfg = state.config.lock().unwrap();
        if schedule.id.is_empty() {
            schedule.id = new_id();
        }
        match cfg.schedules.iter_mut().find(|s| s.id == schedule.id) {
            Some(s) => *s = schedule,
            None => cfg.schedules.push(schedule),
        }
    }
    state.save_config();
    state.wake_watcher();
    Ok(())
}

/// 묶음 전체를 켜거나 끈다.
#[tauri::command]
pub fn set_group_enabled(group: String, enabled: bool, state: State<AppState>) {
    for s in state.config.lock().unwrap().schedules.iter_mut().filter(|s| s.group == group) {
        s.enabled = enabled;
    }
    state.save_config();
    state.wake_watcher();
}

/// 묶음 이름 변경. 새 이름을 비우면 묶음이 풀린다 (시간대는 그대로 남는다).
#[tauri::command]
pub fn rename_group(old: String, new: String, state: State<AppState>) {
    let new: String = new.trim().chars().take(20).collect();
    for s in state.config.lock().unwrap().schedules.iter_mut().filter(|s| s.group == old) {
        s.group = new.clone();
    }
    state.save_config();
}

#[tauri::command]
pub fn delete_schedule(id: String, state: State<AppState>) {
    state.config.lock().unwrap().schedules.retain(|s| s.id != id);
    state.save_config();
    state.wake_watcher();
}

#[derive(Serialize)]
pub struct HolidayRow {
    date: String,
    name: String,
    custom: bool,
}

#[derive(Serialize)]
pub struct CalendarDto {
    enabled: bool,
    country: String,
    countries: Vec<String>,
    custom: Vec<String>,
    upcoming: Vec<HolidayRow>,
    data_last_year: i32,
}

#[tauri::command]
pub fn get_calendar(state: State<AppState>) -> CalendarDto {
    let cfg = state.config.lock().unwrap();
    let h = &cfg.holidays;
    let today = Local::now().date_naive();
    let fmt = |d: chrono::NaiveDate| d.format("%Y-%m-%d").to_string();
    let mut up: Vec<HolidayRow> = crate::holidays::of_country(&h.country)
        .iter()
        .filter(|(d, _)| *d >= today)
        .map(|(d, n)| HolidayRow { date: fmt(*d), name: n.clone(), custom: false })
        .collect();
    up.extend(
        h.custom
            .iter()
            .filter(|d| d.as_str() >= fmt(today).as_str())
            .map(|d| HolidayRow { date: d.clone(), name: "직접 추가".into(), custom: true }),
    );
    up.sort_by(|a, b| a.date.cmp(&b.date));
    up.truncate(12);
    CalendarDto {
        enabled: h.enabled,
        country: h.country.clone(),
        countries: crate::holidays::countries(),
        custom: h.custom.clone(),
        upcoming: up,
        data_last_year: crate::holidays::data().last,
    }
}

#[tauri::command]
pub fn set_calendar(enabled: bool, country: String, state: State<AppState>) -> Result<(), String> {
    if !crate::holidays::countries().contains(&country) {
        return Err("지원하지 않는 나라예요.".into());
    }
    {
        let mut cfg = state.config.lock().unwrap();
        cfg.holidays.enabled = enabled;
        cfg.holidays.country = country;
    }
    state.save_config();
    state.wake_watcher();
    Ok(())
}

/// 임시공휴일 등 직접 추가. date 는 YYYY-MM-DD.
#[tauri::command]
pub fn add_custom_holiday(date: String, state: State<AppState>) -> Result<(), String> {
    chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d").map_err(|_| "날짜 형식이 올바르지 않아요.".to_string())?;
    {
        let mut cfg = state.config.lock().unwrap();
        if !cfg.holidays.custom.contains(&date) {
            cfg.holidays.custom.push(date);
            cfg.holidays.custom.sort();
        }
    }
    state.save_config();
    state.wake_watcher();
    Ok(())
}

#[tauri::command]
pub fn remove_custom_holiday(date: String, state: State<AppState>) {
    state.config.lock().unwrap().holidays.custom.retain(|d| *d != date);
    state.save_config();
    state.wake_watcher();
}

#[tauri::command]
pub fn get_settings(state: State<AppState>) -> crate::store::Settings {
    state.config.lock().unwrap().settings.clone()
}

#[tauri::command]
pub fn set_settings(
    grace_minutes: u32,
    new_game_alerts: bool,
    protect_process: bool,
    font_scale: u32,
    hud_scale: u32,
    state: State<AppState>,
) -> Result<(), String> {
    if grace_minutes > 120 {
        return Err("유예 시간은 120분까지 정할 수 있어요.".into());
    }
    if !(80..=200).contains(&font_scale) || !(80..=200).contains(&hud_scale) {
        return Err("크기는 80%에서 200% 사이로 정해 주세요.".into());
    }
    {
        let mut cfg = state.config.lock().unwrap();
        cfg.settings = crate::store::Settings { grace_minutes, new_game_alerts, protect_process, font_scale, hud_scale };
    }
    state.save_config();
    Ok(())
}

/// Windows 시작 시 자동 실행이 켜져 있는지 (실제 시작 프로그램 등록 상태).
#[tauri::command]
pub fn get_autostart(app: AppHandle) -> bool {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().unwrap_or(false)
}

/// Windows 시작 시 자동 실행을 켜거나 끈다. 켜면 트레이에 숨은 채(`--hidden`) 시작된다.
#[tauri::command]
pub fn set_autostart(enabled: bool, app: AppHandle) -> Result<bool, String> {
    use tauri_plugin_autostart::ManagerExt;
    let al = app.autolaunch();
    let r = if enabled { al.enable() } else { al.disable() };
    r.map_err(|e| format!("시작 프로그램 설정을 바꾸지 못했어요: {e}"))?;
    Ok(al.is_enabled().unwrap_or(false))
}

/// 종료 확인 창의 "종료". 차단 중에는 확인 창을 연 지 30초가 지나야 한다.
#[tauri::command]
pub fn quit_app(app: AppHandle, state: State<AppState>) -> Result<(), String> {
    if state.is_blocking() {
        let waited = state
            .quit_requested
            .lock()
            .unwrap()
            .is_some_and(|t| t.elapsed() >= std::time::Duration::from_secs(crate::ui::QUIT_WAIT_SECS as u64));
        if !waited {
            return Err("차단 중에는 30초를 기다려야 종료할 수 있어요.".into());
        }
    }
    state.save_config();
    state.save_stats();
    crate::protect::mark_quitting(&state.dir);
    app.exit(0);
    Ok(())
}

/// 설정 화면에서 알림 창(HUD) 크기를 미리 보기 위한 샘플.
#[tauri::command]
pub fn preview_hud(app: AppHandle) {
    crate::ui::show_popup(
        &app,
        PopupPayload {
            kind: "blocked".into(),
            names: vec!["예시 게임.exe".into()],
            ends_at: "23:00".into(),
            today_count: 3,
            ..Default::default()
        },
    );
}

/// 종료 확인을 열기만 한다 (설정 화면의 "앱 종료" 버튼).
#[tauri::command]
pub fn request_quit(app: AppHandle) {
    crate::ui::request_quit(&app);
}

/// 새로 발견된 게임을 모두 차단 목록에 넣는다.
#[tauri::command]
pub fn add_pending_games(state: State<AppState>) -> usize {
    let pending: Vec<crate::games::Candidate> = std::mem::take(&mut *state.pending_games.lock().unwrap());
    let mut added = 0;
    {
        let mut cfg = state.config.lock().unwrap();
        for c in pending {
            let n = norm(&c.path);
            if cfg.blocklist.iter().any(|e| norm(Path::new(&e.path)) == n) || c.kind != "folder" || !crate::games::is_safe_dir(&c.path) {
                continue;
            }
            cfg.blocklist.push(BlockEntry {
                id: new_id(),
                name: c.name,
                path: c.path.to_string_lossy().into_owned(),
                size: 0,
                sha256: String::new(),
                kind: "folder".into(),
                icon: c.icon,
            });
            added += 1;
        }
    }
    state.save_config();
    state.wake_watcher();
    added
}

/// 새 게임 알림을 "나중에"로 닫는다. 이미 알려 줬으니 같은 게임으로는 다시 알리지 않는다.
#[tauri::command]
pub fn dismiss_pending_games(state: State<AppState>) {
    state.pending_games.lock().unwrap().clear();
}

#[tauri::command]
pub fn get_popup_payload(state: State<AppState>) -> Option<PopupPayload> {
    state.popup.lock().unwrap().clone()
}
