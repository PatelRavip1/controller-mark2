pub mod aliases;
pub mod config;
pub mod gamepad;
pub mod hidhide;
pub mod input_sim;
pub mod system;
pub mod voice;
pub mod wheel;

use config::{AppSettings, RuntimeState, SharedState, DEFAULT_ALIAS_JSON, DEFAULT_MENUS_JSON};
use gamepad::ControllerProfile;
use hidhide::HidHideStatus;
use serde::Serialize;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use system::{ElevatedOp, SystemStatus};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use voice::{CueKind, ModelPresetInfo};
use wheel::KandoMenuFile;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapPayload {
    pub settings: AppSettings,
    pub profile: ControllerProfile,
    pub menus: KandoMenuFile,
    pub aliases: aliases::AliasConfig,
    pub transcripts: Vec<config::TranscriptEntry>,
    pub logs: Vec<config::ActivityLogEntry>,
    pub mapper_active: bool,
    pub f9_hook_active: bool,
    pub wheel_open: bool,
    pub model_loaded: bool,
    pub controller_connected: bool,
    pub system_status: SystemStatus,
    pub hidhide_status: HidHideStatus,
    pub input_devices: Vec<String>,
    pub model_presets: Vec<ModelPresetInfo>,
}

#[tauri::command]
fn get_bootstrap_data(state: State<'_, SharedState>) -> BootstrapPayload {
    let sys = system::query_system_status();
    let hh = hidhide::query_status(sys.is_elevated);
    BootstrapPayload {
        settings: state.settings.read().clone(),
        profile: state.profile.read().clone(),
        menus: state.menus.read().clone(),
        aliases: state.aliases.read().clone(),
        transcripts: state.transcripts.read().iter().cloned().collect(),
        logs: state.logs.read().iter().cloned().collect(),
        mapper_active: state.mapper_active.load(Ordering::Relaxed),
        f9_hook_active: state.f9_hook_active.load(Ordering::Relaxed),
        wheel_open: state.wheel_open.load(Ordering::Relaxed),
        model_loaded: state.model_loaded.load(Ordering::Relaxed),
        controller_connected: state.controller_connected.load(Ordering::Relaxed),
        system_status: sys,
        hidhide_status: hh,
        input_devices: voice::list_input_devices(),
        model_presets: voice::list_model_presets(&state),
    }
}

#[tauri::command]
fn set_mapper_active(app: AppHandle, state: State<'_, SharedState>, active: bool) {
    state.set_mapper_active(active);
    state.log_and_emit(
        &app,
        "gamepad",
        if active {
            "Controller mapper resumed."
        } else {
            "Controller mapper paused."
        },
    );
    let _ = app.emit("runtime-flags", serde_json::json!({
        "mapperActive": active,
        "f9HookActive": state.f9_hook_active.load(Ordering::Relaxed)
    }));
}

#[tauri::command]
fn set_f9_hook_active(app: AppHandle, state: State<'_, SharedState>, active: bool) {
    state.f9_hook_active.store(active, Ordering::SeqCst);
    state.log_and_emit(
        &app,
        "voice",
        if active {
            "Global F9 voice hotkey enabled."
        } else {
            "Global F9 voice hotkey paused."
        },
    );
    let _ = app.emit("runtime-flags", serde_json::json!({
        "mapperActive": state.mapper_active.load(Ordering::Relaxed),
        "f9HookActive": active
    }));
}

#[tauri::command]
fn save_settings(app: AppHandle, state: State<'_, SharedState>, settings: AppSettings) -> Result<(), String> {
    let model_changed = state.settings.read().voice_model != settings.voice_model;
    *state.settings.write() = settings;
    state.save_settings().map_err(|e| e.to_string())?;
    state.log_and_emit(&app, "system", "Settings saved.");
    if model_changed {
        voice::preload_model_async(app, state.inner().clone());
    }
    Ok(())
}

#[tauri::command]
fn save_profile(app: AppHandle, state: State<'_, SharedState>, profile: ControllerProfile) -> Result<(), String> {
    *state.profile.write() = profile;
    state.save_profile().map_err(|e| e.to_string())?;
    state.log_and_emit(&app, "gamepad", "Controller profile saved.");
    Ok(())
}

#[tauri::command]
fn reset_profile_default(app: AppHandle, state: State<'_, SharedState>) -> Result<ControllerProfile, String> {
    let def = ControllerProfile::default_daily_driver();
    *state.profile.write() = def.clone();
    state.save_profile().map_err(|e| e.to_string())?;
    state.log_and_emit(&app, "gamepad", "Controller profile reset to EasySMX Daily Driver.");
    Ok(def)
}

#[tauri::command]
fn import_amgp_profile(app: AppHandle, state: State<'_, SharedState>, xml: String) -> Result<ControllerProfile, String> {
    let imported = gamepad::import_amgp_xml(&xml).map_err(|e| e.to_string())?;
    *state.profile.write() = imported.clone();
    state.save_profile().map_err(|e| e.to_string())?;
    state.log_and_emit(&app, "gamepad", format!("Imported .amgp profile '{}'.", imported.name));
    Ok(imported)
}

#[tauri::command]
fn save_menus(app: AppHandle, state: State<'_, SharedState>, menus: KandoMenuFile) -> Result<(), String> {
    *state.menus.write() = menus;
    state.save_menus().map_err(|e| e.to_string())?;
    state.log_and_emit(&app, "wheel", "Shortcut wheel saved.");
    Ok(())
}

#[tauri::command]
fn reset_menus_default(app: AppHandle, state: State<'_, SharedState>) -> Result<KandoMenuFile, String> {
    let def: KandoMenuFile = serde_json::from_str(DEFAULT_MENUS_JSON).map_err(|e| e.to_string())?;
    *state.menus.write() = def.clone();
    state.save_menus().map_err(|e| e.to_string())?;
    state.log_and_emit(&app, "wheel", "Shortcut wheel reset to Daily Wheel.");
    Ok(def)
}

#[tauri::command]
fn save_aliases(app: AppHandle, state: State<'_, SharedState>, aliases: aliases::AliasConfig) -> Result<(), String> {
    let compiled = aliases::CompiledAliases::compile(&aliases);
    *state.aliases.write() = aliases;
    *state.compiled_aliases.write() = compiled;
    state.save_aliases().map_err(|e| e.to_string())?;
    state.log_and_emit(&app, "voice", "Voice aliases & hotwords saved.");
    Ok(())
}

#[tauri::command]
fn reset_aliases_default(app: AppHandle, state: State<'_, SharedState>) -> Result<aliases::AliasConfig, String> {
    let def: aliases::AliasConfig = serde_json::from_str(DEFAULT_ALIAS_JSON).map_err(|e| e.to_string())?;
    let compiled = aliases::CompiledAliases::compile(&def);
    *state.aliases.write() = def.clone();
    *state.compiled_aliases.write() = compiled;
    state.save_aliases().map_err(|e| e.to_string())?;
    state.log_and_emit(&app, "voice", "Voice aliases reset to default.");
    Ok(def)
}

#[tauri::command]
fn preview_aliases(state: State<'_, SharedState>, text: String) -> String {
    state.compiled_aliases.read().apply(&text)
}

#[tauri::command]
fn open_wheel_now(app: AppHandle, state: State<'_, SharedState>) {
    wheel::open_wheel(&app, state.inner());
}

#[tauri::command]
fn close_wheel_now(app: AppHandle, state: State<'_, SharedState>) {
    wheel::close_wheel(&app, state.inner());
}

#[tauri::command]
fn wheel_activate_node(app: AppHandle, state: State<'_, SharedState>, index: usize) -> Result<(), String> {
    wheel::activate_node(&app, state.inner(), index).map_err(|e| e.to_string())
}

#[tauri::command]
fn wheel_go_back(app: AppHandle, state: State<'_, SharedState>) {
    wheel::go_back(&app, state.inner());
}

#[tauri::command]
fn test_voice_cue(state: State<'_, SharedState>, kind: String) {
    let vol = state.settings.read().voice_beep_volume;
    let ck = match kind.as_str() {
        "stop" => CueKind::Stop,
        "recording" => CueKind::Recording,
        "error" => CueKind::Error,
        _ => CueKind::Start,
    };
    voice::play_cue(ck, true, vol);
}

#[tauri::command]
async fn download_whisper_model(
    app: AppHandle,
    state: State<'_, SharedState>,
    preset: String,
) -> Result<Vec<ModelPresetInfo>, String> {
    voice::download_model(app, state.inner().clone(), preset)
        .await
        .map_err(|e| e.to_string())?;
    Ok(voice::list_model_presets(&state))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SysAndHidHide {
    system_status: SystemStatus,
    hidhide_status: HidHideStatus,
    model_presets: Vec<ModelPresetInfo>,
}

#[tauri::command]
fn refresh_system_and_hidhide(state: State<'_, SharedState>) -> SysAndHidHide {
    let sys = system::query_system_status();
    let hh = hidhide::query_status(sys.is_elevated);
    SysAndHidHide {
        system_status: sys,
        hidhide_status: hh,
        model_presets: voice::list_model_presets(&state),
    }
}

#[tauri::command]
fn apply_hidhide_setup(app: AppHandle, state: State<'_, SharedState>) -> Result<SysAndHidHide, String> {
    let exe_path = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .to_string_lossy()
        .to_string();
    system::run_elevated_op(ElevatedOp::HidHideSetup { exe_path }).map_err(|e| e.to_string())?;
    state.log_and_emit(&app, "hidhide", "Whitelisted Controller Mark 2 and cloaked controllers.");
    Ok(refresh_system_and_hidhide(state))
}

#[tauri::command]
fn hidhide_set_device(
    app: AppHandle,
    state: State<'_, SharedState>,
    instance_id: String,
    hide: bool,
) -> Result<SysAndHidHide, String> {
    system::run_elevated_op(ElevatedOp::HidHideDevice {
        instance_id: instance_id.clone(),
        hide,
    })
    .map_err(|e| e.to_string())?;
    state.log_and_emit(
        &app,
        "hidhide",
        format!("{} device {}", if hide { "Hidden" } else { "Unhidden" }, instance_id),
    );
    Ok(refresh_system_and_hidhide(state))
}

#[tauri::command]
fn hidhide_set_cloak(app: AppHandle, state: State<'_, SharedState>, enable: bool) -> Result<SysAndHidHide, String> {
    system::run_elevated_op(ElevatedOp::HidHideCloak { enable }).map_err(|e| e.to_string())?;
    state.log_and_emit(
        &app,
        "hidhide",
        if enable { "HidHide cloak enabled." } else { "HidHide cloak disabled." },
    );
    Ok(refresh_system_and_hidhide(state))
}

#[tauri::command]
fn set_ms_gamebar(app: AppHandle, state: State<'_, SharedState>, enable: bool) -> Result<SysAndHidHide, String> {
    system::set_ms_gamebar_silenced(enable).map_err(|e| e.to_string())?;
    state.log_and_emit(
        &app,
        "system",
        if enable {
            "Silenced ms-gamebar popups."
        } else {
            "Restored default ms-gamebar handlers."
        },
    );
    Ok(refresh_system_and_hidhide(state))
}

#[tauri::command]
fn set_startup_task(app: AppHandle, state: State<'_, SharedState>, enable: bool) -> Result<SysAndHidHide, String> {
    let op = if enable {
        let exe_path = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .to_string();
        ElevatedOp::RegisterStartupTask { exe_path }
    } else {
        ElevatedOp::UnregisterStartupTask
    };
    system::run_elevated_op(op).map_err(|e| e.to_string())?;
    state.log_and_emit(
        &app,
        "system",
        if enable {
            "Registered elevated startup task."
        } else {
            "Removed elevated startup task."
        },
    );
    Ok(refresh_system_and_hidhide(state))
}

#[tauri::command]
fn activate_mark2(app: AppHandle, state: State<'_, SharedState>) -> Result<SysAndHidHide, String> {
    let exe_path = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .to_string_lossy()
        .to_string();
    system::run_elevated_op(ElevatedOp::StopLegacyAndSetupHidHide { exe_path })
        .map_err(|e| e.to_string())?;
    state.set_mapper_active(true);
    state.f9_hook_active.store(true, Ordering::SeqCst);
    state.log_and_emit(
        &app,
        "system",
        "Activated Controller Mark 2 (legacy v1 stopped, HidHide configured, live mapper & F9 active).",
    );
    let _ = app.emit(
        "runtime-flags",
        serde_json::json!({ "mapperActive": true, "f9HookActive": true }),
    );
    Ok(refresh_system_and_hidhide(state))
}

#[tauri::command]
fn restore_legacy_v1_cmd(app: AppHandle, state: State<'_, SharedState>) -> Result<SysAndHidHide, String> {
    state.set_mapper_active(false);
    state.f9_hook_active.store(false, Ordering::SeqCst);
    system::restore_legacy_v1().map_err(|e| e.to_string())?;
    state.log_and_emit(
        &app,
        "system",
        "Paused Mark 2 and restored Legacy v1 (AntiMicroX, Kando, Voice).",
    );
    let _ = app.emit(
        "runtime-flags",
        serde_json::json!({ "mapperActive": false, "f9HookActive": false }),
    );
    Ok(refresh_system_and_hidhide(state))
}

#[tauri::command]
fn begin_key_capture_cmd() {
    voice::begin_key_capture();
}

#[tauri::command]
fn cancel_key_capture_cmd() {
    voice::cancel_key_capture();
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[cfg(windows)]
fn apply_noactivate_overlay_style(win: &tauri::WebviewWindow) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };
    if let Ok(raw_hwnd) = win.hwnd() {
        let hwnd = windows::Win32::Foundation::HWND(raw_hwnd.0);
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                ex | (WS_EX_NOACTIVATE.0 as isize) | (WS_EX_TOOLWINDOW.0 as isize),
            );
        }
    }
}

pub fn run(start_minimized: bool) {
    let legacy = system::detect_legacy_v1();
    let runtime = Arc::new(
        RuntimeState::load_or_init(&legacy).expect("failed to initialize Controller Mark 2 state"),
    );

    tauri::Builder::default()
        .manage(runtime.clone())
        .invoke_handler(tauri::generate_handler![
            get_bootstrap_data,
            set_mapper_active,
            set_f9_hook_active,
            save_settings,
            save_profile,
            reset_profile_default,
            import_amgp_profile,
            save_menus,
            reset_menus_default,
            save_aliases,
            reset_aliases_default,
            preview_aliases,
            open_wheel_now,
            close_wheel_now,
            wheel_activate_node,
            wheel_go_back,
            test_voice_cue,
            download_whisper_model,
            refresh_system_and_hidhide,
            apply_hidhide_setup,
            hidhide_set_device,
            hidhide_set_cloak,
            set_ms_gamebar,
            set_startup_task,
            activate_mark2,
            restore_legacy_v1_cmd,
            begin_key_capture_cmd,
            cancel_key_capture_cmd,
            quit_app,
        ])
        .setup(move |app| {
            #[cfg(windows)]
            {
                if let Some(w) = app.get_webview_window("wheel") {
                    apply_noactivate_overlay_style(&w);
                }
                if let Some(hud) = app.get_webview_window("voice-hud") {
                    apply_noactivate_overlay_style(&hud);
                    let _ = hud.set_ignore_cursor_events(true);
                }
            }

            if let Some(main_win) = app.get_webview_window("main") {
                if start_minimized || runtime.settings.read().start_minimized {
                    let _ = main_win.hide();
                } else {
                    let _ = main_win.show();
                }
                let win_clone = main_win.clone();
                main_win.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = win_clone.hide();
                    }
                });
            }

            let open_i = MenuItem::with_id(app, "open", "Open Dashboard", true, None::<&str>)?;
            let toggle_i = MenuItem::with_id(app, "toggle", "Toggle Mapper", true, None::<&str>)?;
            let wheel_i = MenuItem::with_id(app, "wheel", "Open Shortcut Wheel", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Quit Controller Mark 2", true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&open_i, &toggle_i, &wheel_i, &quit_i])?;

            let rt_menu = runtime.clone();
            let mut builder = TrayIconBuilder::with_id("main-tray")
                .menu(&tray_menu)
                .tooltip("Controller Mark 2");
            if let Some(icon) = app.default_window_icon().cloned() {
                builder = builder.icon(icon);
            }
            builder
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "open" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "toggle" => {
                        let next = !rt_menu.mapper_active.load(Ordering::Relaxed);
                        rt_menu.set_mapper_active(next);
                        let _ = app.emit(
                            "runtime-flags",
                            serde_json::json!({
                                "mapperActive": next,
                                "f9HookActive": rt_menu.f9_hook_active.load(Ordering::Relaxed)
                            }),
                        );
                    }
                    "wheel" => {
                        wheel::toggle_wheel(app, &rt_menu);
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                })
                .build(app)?;

            let app_handle = app.handle().clone();
            gamepad::spawn_gamepad_loop(app_handle.clone(), runtime.clone());
            voice::spawn_voice_worker(app_handle.clone(), runtime.clone());
            voice::preload_model_async(app_handle, runtime.clone());

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Controller Mark 2");
}
