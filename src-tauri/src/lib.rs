use serde::Serialize;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc::{self, RecvTimeoutError, Sender},
    Arc,
};
use std::time::{Duration, Instant};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WindowEvent,
};

const DEFAULT_INTERVAL_SECS: u64 = 300; // 5 minutes
const DEFAULT_SITE_URL: &str = "http://localhost:5173";

enum SchedulerCmd {
    /// Start counting down `delay` seconds from now (only called after card is finished/hidden).
    Schedule(Duration),
    /// User opened the window manually — stop counting down while window is visible.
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
}

#[derive(Serialize)]
pub struct SchedulerStatus {
    interval_secs: u64,
    paused: bool,
}

fn show_popup_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.emit("popup-triggered", ());
        let _ = window.unminimize();
        let _ = window.center();
        let _ = window.show();
        let _ = window.set_always_on_top(true);
        let _ = window.set_focus();
    }
}

fn hide_popup_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
}

/// Checks if a local HTTP URL (e.g., http://localhost:5173) is accepting TCP connections.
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

    let authority = rest.split('/').next().unwrap_or("").split('?').next().unwrap_or("");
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

/// Called by the web app when the user finishes (or snoozes) the current card.
/// Hides the window and starts the 5-minute (or configured) countdown from right now.
#[tauri::command]
fn finish_card_and_schedule(
    delay_secs: Option<u64>,
    app: AppHandle,
    state: State<SchedulerState>,
) {
    let secs = delay_secs
        .unwrap_or_else(|| state.interval_secs.load(Ordering::Relaxed))
        .max(1);
    hide_popup_window(&app);
    let _ = state.tx.send(SchedulerCmd::Schedule(Duration::from_secs(secs)));
}

/// Updates the default recurrence interval (in seconds).
#[tauri::command]
fn set_interval_secs(secs: u64, app: AppHandle, state: State<SchedulerState>) {
    let clamped = secs.max(5);
    state.interval_secs.store(clamped, Ordering::Relaxed);
    let _ = state
        .tx
        .send(SchedulerCmd::UpdateInterval(Duration::from_secs(clamped)));
    let _ = app.emit("interval-changed", clamped);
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

fn spawn_scheduler(app: AppHandle) -> Sender<SchedulerCmd> {
    let (tx, rx) = mpsc::channel::<SchedulerCmd>();

    std::thread::spawn(move || {
        // App launches with the window visible, so timer starts idle until user finishes a card.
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
                        show_popup_window(&app);
                        continue;
                    }
                    let wait = deadline.saturating_duration_since(now);
                    match rx.recv_timeout(wait) {
                        Ok(c) => Some(c),
                        Err(RecvTimeoutError::Timeout) => {
                            phase = Phase::ShowingCard;
                            show_popup_window(&app);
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
            let tx = spawn_scheduler(handle.clone());
            let interval_secs = Arc::new(AtomicU64::new(DEFAULT_INTERVAL_SECS));
            let paused = Arc::new(AtomicBool::new(false));

            app.manage(SchedulerState {
                tx: tx.clone(),
                interval_secs: interval_secs.clone(),
                paused: paused.clone(),
            });

            // System Tray / Menu Bar setup
            let show_now = MenuItem::with_id(app, "show_now", "Show Card Now", true, None::<&str>)?;
            let reload_site = MenuItem::with_id(
                app,
                "reload_site",
                "Reload Website (localhost:5173)",
                true,
                None::<&str>,
            )?;
            let toggle_pause =
                MenuItem::with_id(app, "toggle_pause", "Pause Schedule", true, None::<&str>)?;
            let sep1 = PredefinedMenuItem::separator(app)?;
            let int_300 = MenuItem::with_id(
                app,
                "interval_300",
                "Interval: 5 min (Default)",
                true,
                None::<&str>,
            )?;
            let int_600 =
                MenuItem::with_id(app, "interval_600", "Interval: 10 min", true, None::<&str>)?;
            let int_900 =
                MenuItem::with_id(app, "interval_900", "Interval: 15 min", true, None::<&str>)?;
            let int_1800 =
                MenuItem::with_id(app, "interval_1800", "Interval: 30 min", true, None::<&str>)?;
            let int_10 = MenuItem::with_id(
                app,
                "interval_10",
                "Interval: 10 sec (Test)",
                true,
                None::<&str>,
            )?;
            let sep2 = PredefinedMenuItem::separator(app)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;

            let tray_menu = Menu::with_items(
                app,
                &[
                    &show_now,
                    &reload_site,
                    &toggle_pause,
                    &sep1,
                    &int_300,
                    &int_600,
                    &int_900,
                    &int_1800,
                    &int_10,
                    &sep2,
                    &quit,
                ],
            )?;

            let pause_item = toggle_pause.clone();
            let tx_menu = tx.clone();
            let interval_menu = interval_secs.clone();
            let paused_menu = paused.clone();
            let tx_click = tx.clone();

            let _tray = TrayIconBuilder::with_id("main-tray")
                .icon(tauri::include_image!("icons/32x32.png"))
                .tooltip("XKLD Vocab Dojo — 5m reminder")
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| {
                    let id = event.id.as_ref();
                    match id {
                        "show_now" => {
                            let _ = tx_menu.send(SchedulerCmd::ShowingCard);
                            show_popup_window(app);
                        }
                        "reload_site" => {
                            let _ = tx_menu.send(SchedulerCmd::ShowingCard);
                            if let Some(window) = app.get_webview_window("main") {
                                if let Ok(url) = tauri::Url::parse(DEFAULT_SITE_URL) {
                                    let _ = window.navigate(url);
                                }
                                let _ = window.unminimize();
                                let _ = window.center();
                                let _ = window.show();
                                let _ = window.set_always_on_top(true);
                                let _ = window.set_focus();
                            }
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
                        "interval_300" | "interval_600" | "interval_900" | "interval_1800"
                        | "interval_10" => {
                            let secs: u64 = match id {
                                "interval_300" => 300,
                                "interval_600" => 600,
                                "interval_900" => 900,
                                "interval_1800" => 1800,
                                "interval_10" => 10,
                                _ => 300,
                            };
                            interval_menu.store(secs, Ordering::Relaxed);
                            let _ =
                                tx_menu.send(SchedulerCmd::UpdateInterval(Duration::from_secs(secs)));
                            let _ = app.emit("interval-changed", secs);
                        }
                        "quit" => {
                            app.exit(0);
                        }
                        _ => {}
                    }
                })
                .on_tray_icon_event(move |tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let _ = tx_click.send(SchedulerCmd::ShowingCard);
                        show_popup_window(tray.app_handle());
                    }
                })
                .build(app)?;

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                // Hide to system tray and start countdown instead of closing the app
                api.prevent_close();
                let _ = window.hide();
                let state = window.app_handle().state::<SchedulerState>();
                let secs = state.interval_secs.load(Ordering::Relaxed);
                let _ = state.tx.send(SchedulerCmd::Schedule(Duration::from_secs(secs)));
            }
        })
        .invoke_handler(tauri::generate_handler![
            check_url_reachable,
            finish_card_and_schedule,
            set_interval_secs,
            get_scheduler_status,
            set_paused
        ])
        .run(tauri::generate_context!())
        .expect("error while running XKLD Vocab Dojo");
}
