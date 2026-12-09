mod ui_custom;
mod blocker;
mod datadir;
mod commands;
mod games;
mod holidays;
mod icon;
mod newgames;
mod protect;
mod stats;
mod steam;
mod store;
mod timer;
mod ui;
mod watcher;

use std::sync::Mutex;
use tauri::{Manager, RunEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

/// `--name <값>` 형태의 인자 값.
fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

pub fn run() {
    let args: Vec<String> = std::env::args().collect();

    // 보조(감시) 프로세스로 실행된 경우: 창 없이 본체만 지켜본다.
    if args.iter().any(|a| a == "--watchdog") {
        let i = args.iter().position(|a| a == "--watchdog").unwrap();
        let pid = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(0);
        let dir = args.get(i + 2).map(std::path::PathBuf::from).unwrap_or_default();
        protect::run_watchdog(pid, dir);
        return;
    }

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| ui::show_main(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--hidden"])))
        .setup(|app| {
            let dir = datadir::resolve(app.handle(), "AxNox Focus")?;
            std::fs::create_dir_all(&dir)?;
            let (tx, rx) = std::sync::mpsc::channel();
            let mut config: store::Config = store::load(&dir.join("config.json"));
            let stats: stats::Stats = store::load(&dir.join("stats.json"));

            // 개발 빌드는 자동 실행에 등록하지 않는다. 처음 한 번만 등록하고 이후엔 사용자 선택을 존중.
            if !cfg!(debug_assertions) && !config.autostart_initialized {
                let _ = app.autolaunch().enable();
                config.autostart_initialized = true;
                store::save(&dir.join("config.json"), &config);
            } else if !cfg!(debug_assertions) && app.autolaunch().is_enabled().unwrap_or(false) {
                // 켜져 있으면 등록된 경로를 지금 실행 파일로 다시 쓴다. (설치 위치·폴더가 바뀌어도 부팅 때 켜지도록)
                let _ = app.autolaunch().enable();
            }

            app.manage(store::AppState {
                dir,
                config: Mutex::new(config),
                stats: Mutex::new(stats),
                popup: Mutex::new(None),
                last_popup: Mutex::new(None),
                wake: Mutex::new(tx),
                quit_requested: Mutex::new(None),
                pending_games: Mutex::new(Vec::new()),
            });

            // 이전 버전에서 아이콘 없이 추가된 Steam 폴더 항목에 아이콘을 채운다.
            {
                let handle = app.handle().clone();
                let need = handle.state::<store::AppState>().config.lock().unwrap().blocklist.iter().any(|e| e.icon.is_none());
                if need {
                    std::thread::spawn(move || {
                        let found = games::scan_all();
                        let st = handle.state::<store::AppState>();
                        let mut cfg = st.config.lock().unwrap();
                        for e in cfg.blocklist.iter_mut().filter(|e| e.icon.is_none()) {
                            let n = blocker::norm(std::path::Path::new(&e.path));
                            e.icon = found.iter().find(|c| blocker::norm(&c.path) == n).and_then(|c| c.icon.clone());
                        }
                        drop(cfg);
                        st.save_config();
                    });
                }
            }

            ui::setup_tray(app.handle())?;
            watcher::spawn(app.handle().clone(), rx);
            newgames::spawn(app.handle().clone());

            // 작업 관리자로 끄는 것을 막고 강제 종료돼도 되살린다. 개발 빌드에서는 켜지 않는다.
            let st = app.state::<store::AppState>();
            if !cfg!(debug_assertions) && st.config.lock().unwrap().settings.protect_process {
                protect::start(&st.dir, arg_value(&std::env::args().collect::<Vec<_>>(), "--wd").and_then(|s| s.parse().ok()));
            }

            // 시작 프로그램으로 켜졌을 땐 트레이에만 숨어 있는다.
            if !std::env::args().any(|a| a == "--hidden") {
                ui::show_main(app.handle());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::get_blocklist,
            commands::pick_exe,
            commands::add_exe,
            commands::remove_exe,
            commands::scan_games,
            commands::add_games,
            commands::list_running,
            commands::get_schedules,
            commands::save_schedule,
            commands::delete_schedule,
            commands::set_group_enabled,
            commands::rename_group,
            commands::get_calendar,
            commands::set_calendar,
            commands::add_custom_holiday,
            commands::remove_custom_holiday,
            commands::get_popup_payload,
            commands::get_settings,
            commands::set_settings,
            commands::get_autostart,
            commands::set_autostart,
            commands::quit_app,
            commands::request_quit,
            commands::preview_hud,
            commands::add_pending_games,
            commands::dismiss_pending_games,
        ])
        .build({ let mut ctx = tauri::generate_context!(); ui_custom::apply(&mut ctx, "focus"); ctx })
        .expect("error while building tauri application");

    app.run(|_app, event| {
        // 창을 모두 닫아도 종료하지 않고 트레이에 남는다. (트레이 메뉴의 종료는 exit 으로 처리)
        if let RunEvent::ExitRequested { api, code, .. } = event {
            if code.is_none() {
                api.prevent_exit();
            }
        }
    });
}
