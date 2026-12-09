//! 차단 시간 안에서만 주기적으로 프로세스를 확인하고, 차단 대상이면 종료한다.
//! 프로세스 시작 이벤트(WMI/ETW)는 쓰지 않는다.
use crate::blocker::Matcher;
use crate::store::AppState;
use crate::{timer, ui};
use chrono::Local;
use std::collections::HashSet;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use tauri::{AppHandle, Emitter, Manager};

const POLL: Duration = Duration::from_millis(1500);

struct Grace {
    deadline: Instant,
    deadline_ms: i64,
    pids: HashSet<u32>,
    names: Vec<String>,
    /// 아직 하지 않은 마감 직전 알림(남은 초). 처음 유예보다 짧은 것만 쓴다.
    reminders: Vec<u64>,
}

pub fn spawn(app: AppHandle, wake: Receiver<()>) {
    std::thread::Builder::new()
        .name("watcher".into())
        .spawn(move || run(app, wake))
        .expect("spawn watcher");
}

fn run(app: AppHandle, wake: Receiver<()>) {
    let state = app.state::<AppState>();
    let mut sys = System::new().expect("sysinfo");
    let mut matcher = Matcher::default();
    let mut grace: Option<Grace> = None;
    // 앱을 (재)시작했을 때 이미 차단 중이면 유예 없이 바로 적용한다.
    let mut prev_blocking = {
        let cfg = state.config.lock().unwrap();
        timer::status(&cfg.schedules, Local::now().naive_local(), &cfg.holidays.set()).blocking
    };

    loop {
        let (schedules, entries, holidays) = {
            let c = state.config.lock().unwrap();
            (c.schedules.clone(), c.blocklist.clone(), c.holidays.set())
        };
        let now = Local::now().naive_local();
        let status = timer::status(&schedules, now, &holidays);

        if !status.blocking {
            if prev_blocking {
                prev_blocking = false;
                grace = None;
                matcher.clear();
                let _ = app.emit("state-changed", ());
            }
            // 차단 시간이 아니면 감시하지 않고 다음 시작까지 잔다 (설정 변경 시 깨어남).
            let wait = status
                .next_start
                .map(|n| (n - now).to_std().unwrap_or_default())
                .unwrap_or(Duration::from_secs(30))
                .clamp(Duration::from_secs(1), Duration::from_secs(30));
            let _ = wake.recv_timeout(wait);
            continue;
        }

        let just_started = !prev_blocking;
        prev_blocking = true;
        if just_started {
            let _ = app.emit("state-changed", ());
        }

        if !entries.is_empty() {
            sys.refresh_processes_specifics(
                ProcessesToUpdate::All,
                true,
                ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
            );
            let me = std::process::id();
            let mut hits = Vec::new();
            for (pid, p) in sys.processes() {
                if pid.as_u32() == me {
                    continue;
                }
                let Some(exe) = p.exe() else { continue };
                if let Some(i) = matcher.find(&entries, exe) {
                    hits.push((pid.as_u32(), p.name().to_string_lossy().into_owned(), i));
                }
            }

            let ends = status.ends_at.map(|e| e.format("%H:%M").to_string()).unwrap_or_default();

            // 차단이 막 시작됐을 때 이미 켜져 있던 프로그램은 설정한 유예 시간(기본 20분) 뒤에 종료.
            let grace_secs = state.config.lock().unwrap().settings.grace_minutes as u64 * 60;
            if just_started && !hits.is_empty() && grace_secs > 0 {
                let total = Duration::from_secs(grace_secs);
                let g = Grace {
                    deadline: Instant::now() + total,
                    deadline_ms: (chrono::Utc::now() + chrono::Duration::from_std(total).unwrap()).timestamp_millis(),
                    pids: hits.iter().map(|h| h.0).collect(),
                    names: unique(hits.iter().map(|h| h.1.clone())),
                    reminders: [300u64, 60].into_iter().filter(|r| *r < grace_secs).collect(),
                };
                ui::show_popup(&app, grace_popup(&g, &ends, today_count(&state)));
                grace = Some(g);
            }

            // 마감 5분 전, 1분 전에 다시 알려서 저장할 시간을 준다.
            if let Some(g) = grace.as_mut() {
                let left = g.deadline.saturating_duration_since(Instant::now()).as_secs();
                if let Some(m) = g.reminders.iter().copied().filter(|r| left <= *r).min() {
                    g.reminders.retain(|r| *r < m);
                    if left > 0 {
                        ui::show_popup(&app, grace_popup(g, &ends, today_count(&state)));
                    }
                }
            }

            let mut killed = Vec::new();
            for (pid, name, idx) in &hits {
                if let Some(g) = &grace {
                    if g.pids.contains(pid) && Instant::now() < g.deadline {
                        continue;
                    }
                }
                let ok = sys.process(sysinfo::Pid::from_u32(*pid)).map(|p| p.kill()).unwrap_or(false);
                if ok {
                    state.stats.lock().unwrap().record(&entries[*idx].id, name);
                    killed.push(name.clone());
                }
            }
            if grace.as_ref().is_some_and(|g| Instant::now() >= g.deadline) {
                grace = None;
            }

            if !killed.is_empty() {
                state.save_stats();
                ui::show_popup(
                    &app,
                    ui::PopupPayload {
                        kind: "blocked".into(),
                        names: unique(killed.into_iter()),
                        ends_at: ends,
                        today_count: today_count(&state),
                        ..Default::default()
                    },
                );
                let _ = app.emit("state-changed", ());
            }
        }

        let _ = wake.recv_timeout(POLL);
    }
}

fn grace_popup(g: &Grace, ends: &str, today: u32) -> ui::PopupPayload {
    ui::PopupPayload {
        kind: "grace".into(),
        names: g.names.clone(),
        ends_at: ends.to_string(),
        today_count: today,
        deadline_ms: g.deadline_ms,
        ..Default::default()
    }
}

fn today_count(state: &AppState) -> u32 {
    state.stats.lock().unwrap().count_on(Local::now().date_naive())
}

fn unique(it: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    it.filter(|n| seen.insert(n.to_lowercase())).collect()
}
