//! 트레이, 메인 창, 차단 알림 창.
//! 창은 필요할 때만 만들고 닫으면 웹뷰를 버려서 평소 메모리를 최소화한다.
use crate::store::AppState;
use serde::Serialize;
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

#[derive(Serialize, Clone, Default)]
pub struct PopupPayload {
    /// "blocked" | "grace" | "quit" | "newgames"
    pub kind: String,
    pub names: Vec<String>,
    pub ends_at: String,
    pub today_count: u32,
    pub deadline_ms: i64,
    /// quit: 확인 버튼이 켜지기까지 기다릴 초
    pub wait_secs: u32,
    /// newgames: 새로 발견된 게임 수
    pub count: u32,
}

const BG: Color = Color(12, 12, 16, 255);
/// 알림이 계속 뜰 때 포커스를 다시 가져가는 최소 간격.
const REFOCUS_EVERY: Duration = Duration::from_secs(10);

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "열기", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "종료", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    TrayIconBuilder::with_id("tray")
        .icon(app.default_window_icon().unwrap().clone())
        .tooltip("AxNox Focus")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id.as_ref() {
            "open" => show_main(app),
            "quit" => request_quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

pub fn show_main(app: &AppHandle) {
    let app = app.clone();
    // 창 생성은 메인 스레드를 막지 않도록 별도 스레드에서.
    std::thread::spawn(move || {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
            return;
        }
        let _ = WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
            .title("AxNox Focus")
            .inner_size(900.0, 620.0)
            .min_inner_size(760.0, 520.0)
            .decorations(false)
            .background_color(BG)
            .center()
            .build();
    });
}

pub fn show_popup(app: &AppHandle, payload: PopupPayload) {
    let state = app.state::<AppState>();
    *state.popup.lock().unwrap() = Some(payload.clone());

    let refocus = {
        let mut last = state.last_popup.lock().unwrap();
        // 종료 확인·새 게임 알림은 사용자가 직접 연 것이거나 한 번뿐이라 바로 띄운다.
        let ok = payload.kind == "quit" || payload.kind == "newgames" || last.map_or(true, |t| t.elapsed() >= REFOCUS_EVERY);
        if ok {
            *last = Some(Instant::now());
        }
        ok
    };

    let steal_focus = payload.kind != "newgames";
    let scale = state.config.lock().unwrap().settings.hud_scale.clamp(80, 200) as f64 / 100.0;
    let (win_w, win_h) = (340.0 * scale, 330.0 * scale);
    let app = app.clone();
    std::thread::spawn(move || {
        let w = match app.get_webview_window("popup") {
            Some(w) => {
                let _ = w.set_size(tauri::LogicalSize::new(win_w, win_h));
                let _ = w.emit("popup:update", payload);
                w
            }
            None => {
                let built = WebviewWindowBuilder::new(&app, "popup", WebviewUrl::App("popup.html".into()))
                    .title("AxNox Focus")
                    .inner_size(win_w, win_h)
                    .resizable(false)
                    .decorations(false)
                    .transparent(true)
                    .shadow(false)
                    .skip_taskbar(true)
                    .always_on_top(true)
                    .focused(payload.kind != "newgames")
                    .center()
                    .build();
                match built {
                    Ok(w) => w,
                    Err(_) => return,
                }
            }
        };
        if refocus {
            // 포커스 훔치기 방지를 피하기 위해 잠깐 맨 위에 고정했다가 푼다.
            let _ = w.show();
            let _ = w.set_always_on_top(true);
            if steal_focus {
                let _ = w.set_focus();
            }
            std::thread::sleep(Duration::from_millis(900));
            let _ = w.set_always_on_top(false);
        }
    });
}

/// 트레이의 "종료": 바로 끄지 않고 확인 창을 띄운다. 차단 중에는 30초를 기다려야 종료할 수 있다.
pub fn request_quit(app: &AppHandle) {
    let state = app.state::<AppState>();
    *state.quit_requested.lock().unwrap() = Some(Instant::now());
    let blocking = state.is_blocking();
    show_popup(
        app,
        PopupPayload { kind: "quit".into(), wait_secs: if blocking { QUIT_WAIT_SECS } else { 0 }, ..Default::default() },
    );
}

/// 차단 중 종료 확인까지 기다리는 시간(초).
pub const QUIT_WAIT_SECS: u32 = 30;
