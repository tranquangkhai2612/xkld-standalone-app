use serde::{Deserialize, Serialize};
use std::fs;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc::{self, RecvTimeoutError, Sender},
    Arc, Mutex,
};
use std::time::{Duration, Instant};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WindowEvent,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub site_url: String,
    pub lessons: Vec<u32>,
    pub interval_secs: u64,
    pub quiz_mode: String,
    pub auto_speak: bool,
    pub sound_effects: bool,
    pub theme: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            site_url: "http://localhost:5173".to_string(),
            lessons: vec![1, 2, 3, 4, 5, 6, 7],
            interval_secs: 300, // 5 minutes
            quiz_mode: "ja_to_vi".to_string(),
            auto_speak: true,
            sound_effects: true,
            theme: "zen-light".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ConfigResponse {
    pub config: AppConfig,
    pub config_path: String,
}

#[derive(Serialize)]
pub struct SchedulerStatus {
    pub interval_secs: u64,
    pub paused: bool,
}

enum SchedulerCmd {
    /// Start counting down `delay` seconds from now (only called after card is finished/hidden).
    Schedule(Duration),
    /// User opened the card manually — stop counting down while card is visible.
    ShowingCard,
    /// Toggle or set pause state.
    SetPaused(bool),
    /// Update active countdown if one is running.
    UpdateInterval(Duration),
}

enum Phase {
    ShowingCard,
    CountingDown { deadline: Instant },
    Paused { remaining: Option<Duration> },
}

pub struct SchedulerState {
    tx: Sender<SchedulerCmd>,
    interval_secs: Arc<AtomicU64>,
    paused: Arc<AtomicBool>,
    config: Arc<Mutex<AppConfig>>,
    config_path: PathBuf,
}

fn normalize_base_url(raw: &str) -> String {
    raw.trim().trim_end_matches('/').to_string()
}

fn build_mode_url(base_url: &str, mode: &str) -> String {
    let base = normalize_base_url(base_url);
    let safe_base = if base.is_empty() {
        "http://localhost:5173".to_string()
    } else {
        base
    };
    format!("{}/?mode={}", safe_base, mode)
}

fn write_config_toml(path: &Path, config: &AppConfig) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {}", e))?;
    }
    let serialized =
        toml::to_string_pretty(config).map_err(|e| format!("Failed to serialize TOML: {}", e))?;
    fs::write(path, serialized).map_err(|e| format!("Failed to write config.toml: {}", e))
}

fn load_or_create_config(path: &Path) -> AppConfig {
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(mut parsed) = toml::from_str::<AppConfig>(&raw) {
            if parsed.lessons.is_empty() {
                parsed.lessons = vec![1];
            }
            if parsed.interval_secs < 5 {
                parsed.interval_secs = 5;
            }
            if normalize_base_url(&parsed.site_url).is_empty() {
                parsed.site_url = AppConfig::default().site_url;
            } else {
                parsed.site_url = normalize_base_url(&parsed.site_url);
            }
            return parsed;
        }
    }
    let default_cfg = AppConfig::default();
    let _ = write_config_toml(path, &default_cfg);
    default_cfg
}

fn position_window_bottom_right(window: &tauri::WebviewWindow) {
    let monitor = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten());

    let Some(monitor) = monitor else {
        return;
    };

    let mon_pos = monitor.position();
    let mon_size = monitor.size();
    let Ok(win_size) = window.outer_size() else {
        return;
    };

    let scale = monitor.scale_factor();
    let margin_x = (16.0 * scale).round() as i32;
    let margin_bottom = (56.0 * scale).round() as i32;

    let x = (mon_pos.x + mon_size.width as i32 - win_size.width as i32 - margin_x).max(mon_pos.x);
    let y = (mon_pos.y + mon_size.height as i32 - win_size.height as i32 - margin_bottom)
        .max(mon_pos.y);

    let _ = window.set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(
        x, y,
    )));
}

fn show_mode_window(app: &AppHandle, mode: &str, emit_popup_if_already_on_popup: bool) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };

    let site_url = {
        let state = app.state::<SchedulerState>();
        let guard = state.config.lock().unwrap();
        guard.site_url.clone()
    };

    let already_on_popup = window
        .url()
        .map(|u| u.query().unwrap_or("").contains("mode=popup"))
        .unwrap_or(false);

    if mode == "popup" && already_on_popup {
        if emit_popup_if_already_on_popup {
            let _ = window.emit("popup-triggered", ());
        }
    } else {
        let target = build_mode_url(&site_url, mode);
        if let Ok(parsed) = tauri::Url::parse(&target) {
            let _ = window.navigate(parsed);
        }
    }

    let _ = window.unminimize();
    position_window_bottom_right(&window);
    let _ = window.show();
    let _ = window.set_always_on_top(true);
    let _ = window.set_focus();
}

fn hide_popup_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
}

#[tauri::command]
fn check_url_reachable(url: String) -> bool {
    let trimmed = url.trim();
    let (default_port, rest) = if let Some(s) = trimmed.strip_prefix("https://") {
        (443u16, s)
    } else if let Some(s) = trimmed.strip_prefix("http://") {
        (80u16, s)
    } else {
        (80u16, trimmed)
    };

    let authority = rest
        .split('/')
        .next()
        .unwrap_or("")
        .split('?')
        .next()
        .unwrap_or("");
    if authority.is_empty() {
        return false;
    }

    let addr_str = if authority.contains(':') {
        authority.to_string()
    } else {
        format!("{}:{}", authority, default_port)
    };

    let Ok(addrs) = addr_str.to_socket_addrs() else {
        return false;
    };

    for addr in addrs {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok() {
            return true;
        }
    }
    false
}

#[tauri::command]
fn get_config(state: State<SchedulerState>) -> ConfigResponse {
    let cfg = state.config.lock().unwrap().clone();
    ConfigResponse {
        config: cfg,
        config_path: state.config_path.to_string_lossy().to_string(),
    }
}

#[tauri::command]
fn save_config(
    mut config: AppConfig,
    app: AppHandle,
    state: State<SchedulerState>,
) -> Result<ConfigResponse, String> {
    if config.lessons.is_empty() {
        return Err("Select at least one lesson.".to_string());
    }
    config.lessons.sort_unstable();
    config.lessons.dedup();

    if config.interval_secs < 5 {
        config.interval_secs = 5;
    }
    config.site_url = normalize_base_url(&config.site_url);
    if config.site_url.is_empty() {
        return Err("Website URL cannot be empty.".to_string());
    }
    if config.quiz_mode.trim().is_empty() {
        config.quiz_mode = "ja_to_vi".to_string();
    }
    if config.theme != "zen-dark" {
        config.theme = "zen-light".to_string();
    }

    write_config_toml(&state.config_path, &config)?;

    {
        let mut guard = state.config.lock().unwrap();
        *guard = config.clone();
    }

    state
        .interval_secs
        .store(config.interval_secs, Ordering::Relaxed);
    let _ = state
        .tx
        .send(SchedulerCmd::UpdateInterval(Duration::from_secs(
            config.interval_secs,
        )));

    let resp = ConfigResponse {
        config,
        config_path: state.config_path.to_string_lossy().to_string(),
    };
    let _ = app.emit("config-updated", &resp);
    Ok(resp)
}

#[tauri::command]
fn open_config_page(app: AppHandle, state: State<SchedulerState>) {
    let _ = state.tx.send(SchedulerCmd::ShowingCard);
    show_mode_window(&app, "config", false);
}

#[tauri::command]
fn open_popup_page(app: AppHandle, state: State<SchedulerState>) {
    let _ = state.tx.send(SchedulerCmd::ShowingCard);
    show_mode_window(&app, "popup", true);
}

#[tauri::command]
fn finish_card_and_schedule(
    delay_secs: Option<u64>,
    app: AppHandle,
    state: State<SchedulerState>,
) {
    let secs = delay_secs
        .unwrap_or_else(|| state.interval_secs.load(Ordering::Relaxed))
        .max(5);
    hide_popup_window(&app);
    let _ = state
        .tx
        .send(SchedulerCmd::Schedule(Duration::from_secs(secs)));
}

#[tauri::command]
fn get_scheduler_status(state: State<SchedulerState>) -> SchedulerStatus {
    SchedulerStatus {
        interval_secs: state.interval_secs.load(Ordering::Relaxed),
        paused: state.paused.load(Ordering::Relaxed),
    }
}

#[tauri::command]
fn set_paused(paused: bool, app: AppHandle, state: State<SchedulerState>) {
    state.paused.store(paused, Ordering::Relaxed);
    let _ = state.tx.send(SchedulerCmd::SetPaused(paused));
    let _ = app.emit("pause-changed", paused);
}

#[tauri::command]
async fn fetch_tts_audio(text: String, lang: String) -> Result<Vec<u8>, String> {
    let clean_text = text.trim().to_string();
    if clean_text.is_empty() {
        return Err("Empty TTS text".to_string());
    }
    let clean_lang = if lang.trim().is_empty() {
        "ja".to_string()
    } else {
        lang.trim().to_string()
    };

    tauri::async_runtime::spawn_blocking(move || {
        let mut cmd = Command::new("curl");
        cmd.args([
            "-fsSL",
            "--max-time",
            "8",
            "-G",
            "--data-urlencode",
            "ie=UTF-8",
            "--data-urlencode",
            "client=gtx",
            "--data-urlencode",
            &format!("tl={}", clean_lang),
            "--data-urlencode",
            &format!("q={}", clean_text),
            "https://translate.googleapis.com/translate_tts",
        ]);

        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let output = cmd
            .output()
            .map_err(|e| format!("Failed to run curl for TTS: {}", e))?;

        if !output.status.success() || output.stdout.is_empty() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("TTS fetch failed: {}", stderr));
        }

        Ok(output.stdout)
    })
    .await
    .map_err(|e| format!("TTS task error: {}", e))?
}

fn spawn_scheduler(app: AppHandle) -> Sender<SchedulerCmd> {
    let (tx, rx) = mpsc::channel::<SchedulerCmd>();

    std::thread::spawn(move || {
        let mut phase = Phase::ShowingCard;

        loop {
            let cmd = match &phase {
                Phase::ShowingCard | Phase::Paused { .. } => match rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => break,
                },
                Phase::CountingDown { deadline } => {
                    let now = Instant::now();
                    if now >= *deadline {
                        phase = Phase::ShowingCard;
                        show_mode_window(&app, "popup", true);
                        continue;
                    }
                    let wait = deadline.saturating_duration_since(now);
                    match rx.recv_timeout(wait) {
                        Ok(c) => Some(c),
                        Err(RecvTimeoutError::Timeout) => {
                            phase = Phase::ShowingCard;
                            show_mode_window(&app, "popup", true);
                            continue;
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            };

            if let Some(cmd) = cmd {
                match cmd {
                    SchedulerCmd::Schedule(duration) => match phase {
                        Phase::Paused { .. } => {
                            phase = Phase::Paused {
                                remaining: Some(duration),
                            };
                        }
                        _ => {
                            phase = Phase::CountingDown {
                                deadline: Instant::now() + duration,
                            };
                        }
                    },
                    SchedulerCmd::ShowingCard => {
                        phase = Phase::ShowingCard;
                    }
                    SchedulerCmd::SetPaused(pause) => {
                        if pause {
                            let rem = match phase {
                                Phase::CountingDown { deadline } => {
                                    Some(deadline.saturating_duration_since(Instant::now()))
                                }
                                Phase::Paused { remaining } => remaining,
                                Phase::ShowingCard => None,
                            };
                            phase = Phase::Paused { remaining: rem };
                        } else if let Phase::Paused { remaining } = phase {
                            phase = match remaining {
                                Some(rem) => Phase::CountingDown {
                                    deadline: Instant::now() + rem,
                                },
                                None => Phase::ShowingCard,
                            };
                        }
                    }
                    SchedulerCmd::UpdateInterval(duration) => {
                        if let Phase::CountingDown { .. } = phase {
                            phase = Phase::CountingDown {
                                deadline: Instant::now() + duration,
                            };
                        } else if let Phase::Paused { remaining: Some(_) } = phase {
                            phase = Phase::Paused {
                                remaining: Some(duration),
                            };
                        }
                    }
                }
            }
        }
    });

    tx
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            let config_dir = app
                .path()
                .app_config_dir()
                .unwrap_or_else(|_| PathBuf::from("."));
            let config_path = config_dir.join("config.toml");
            let loaded_config = load_or_create_config(&config_path);

            let tx = spawn_scheduler(handle.clone());
            let interval_secs = Arc::new(AtomicU64::new(loaded_config.interval_secs));
            let paused = Arc::new(AtomicBool::new(false));
            let config = Arc::new(Mutex::new(loaded_config));

            app.manage(SchedulerState {
                tx: tx.clone(),
                interval_secs,
                paused: paused.clone(),
                config,
                config_path,
            });

            if let Some(window) = app.get_webview_window("main") {
                position_window_bottom_right(&window);
            }

            let show_now =
                MenuItem::with_id(app, "show_now", "Show Flashcard Now", true, None::<&str>)?;
            let open_config = MenuItem::with_id(
                app,
                "open_config",
                "Configure Flashcard...",
                true,
                None::<&str>,
            )?;
            let toggle_pause =
                MenuItem::with_id(app, "toggle_pause", "Pause Schedule", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;

            let tray_menu = Menu::with_items(
                app,
                &[&show_now, &open_config, &toggle_pause, &sep, &quit],
            )?;

            let pause_item = toggle_pause.clone();
            let tx_menu = tx.clone();
            let paused_menu = paused.clone();
            let tx_click = tx.clone();

            let _tray = TrayIconBuilder::with_id("main-tray")
                .icon(tauri::include_image!("icons/32x32.png"))
                .tooltip("XKLD Vocab Dojo")
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "show_now" => {
                        let _ = tx_menu.send(SchedulerCmd::ShowingCard);
                        show_mode_window(app, "popup", true);
                    }
                    "open_config" => {
                        let _ = tx_menu.send(SchedulerCmd::ShowingCard);
                        show_mode_window(app, "config", false);
                    }
                    "toggle_pause" => {
                        let next = !paused_menu.load(Ordering::Relaxed);
                        paused_menu.store(next, Ordering::Relaxed);
                        let _ = tx_menu.send(SchedulerCmd::SetPaused(next));
                        let _ = pause_item.set_text(if next {
                            "Resume Schedule"
                        } else {
                            "Pause Schedule"
                        });
                        let _ = app.emit("pause-changed", next);
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(move |tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let _ = tx_click.send(SchedulerCmd::ShowingCard);
                        show_mode_window(tray.app_handle(), "popup", true);
                    }
                })
                .build(app)?;

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
                let state = window.app_handle().state::<SchedulerState>();
                let secs = state.interval_secs.load(Ordering::Relaxed);
                let _ = state
                    .tx
                    .send(SchedulerCmd::Schedule(Duration::from_secs(secs)));
            }
        })
        .invoke_handler(tauri::generate_handler![
            check_url_reachable,
            fetch_tts_audio,
            get_config,
            save_config,
            open_config_page,
            open_popup_page,
            finish_card_and_schedule,
            get_scheduler_status,
            set_paused
        ])
        .run(tauri::generate_context!())
        .expect("error while running XKLD Vocab Dojo");
}
