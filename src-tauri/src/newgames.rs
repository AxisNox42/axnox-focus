//! 새로 설치된 게임을 주기적으로 찾아서 알려 준다. 처음 한 번은 조용히 현재 목록을 기억해 두기만 한다.
use crate::blocker::norm;
use crate::games;
use crate::store::AppState;
use crate::ui;
use std::collections::HashSet;
use std::time::Duration;
use tauri::{AppHandle, Manager};

const FIRST_DELAY: Duration = Duration::from_secs(60);
const EVERY: Duration = Duration::from_secs(10 * 60);

pub fn spawn(app: AppHandle) {
    std::thread::Builder::new()
        .name("newgames".into())
        .spawn(move || {
            std::thread::sleep(FIRST_DELAY);
            loop {
                check(&app);
                std::thread::sleep(EVERY);
            }
        })
        .ok();
}

fn check(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !state.config.lock().unwrap().settings.new_game_alerts {
        return;
    }
    let found: Vec<games::Candidate> = games::scan_all().into_iter().filter(|c| !c.launcher).collect();

    let fresh: Vec<games::Candidate> = {
        let mut cfg = state.config.lock().unwrap();
        let listed: HashSet<String> = cfg.blocklist.iter().map(|e| norm(std::path::Path::new(&e.path))).collect();
        if !cfg.games_seeded {
            // 처음엔 이미 있던 게임을 전부 "알고 있는 것"으로 기록만 한다.
            cfg.known_games = found.iter().map(|c| norm(&c.path)).collect();
            cfg.games_seeded = true;
            drop(cfg);
            state.save_config();
            return;
        }
        let known: HashSet<String> = cfg.known_games.iter().cloned().collect();
        let fresh: Vec<_> = found.into_iter().filter(|c| !known.contains(&norm(&c.path)) && !listed.contains(&norm(&c.path))).collect();
        cfg.known_games.extend(fresh.iter().map(|c| norm(&c.path)));
        fresh
    };
    if fresh.is_empty() {
        return;
    }
    state.save_config();
    // 아직 처리하지 않은 게임까지 모두 합쳐서 한 번에 보여 준다.
    let (names, count) = {
        let mut pending = state.pending_games.lock().unwrap();
        pending.extend(fresh);
        (pending.iter().map(|c| c.name.clone()).collect::<Vec<_>>(), pending.len() as u32)
    };
    ui::show_popup(app, ui::PopupPayload { kind: "newgames".into(), names, count, ..Default::default() });
}
