use anyhow::{Context, Result};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};

pub const DEFAULT_MENUS_JSON: &str = include_str!("../defaults/menus.json");
pub const DEFAULT_ALIAS_JSON: &str = include_str!("../defaults/alias.json");
pub const DEFAULT_AMGP_XML: &str = include_str!("../defaults/easysmx_daily_driver.gamecontroller.amgp");

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum OutputMethod {
    Paste,
    TerminalPaste,
    Type,
    TypeAndClipboard,
    Clipboard,
}

impl Default for OutputMethod {
    fn default() -> Self {
        Self::Paste
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum HotkeyMode {
    Hold,
    Toggle,
}

impl Default for HotkeyMode {
    fn default() -> Self {
        Self::Hold
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub voice_model: String,
    pub voice_hotkey: String,
    pub voice_hotkey_mode: HotkeyMode,
    pub voice_language: String,
    pub voice_beam_size: i32,
    pub voice_input_device: Option<String>,
    pub voice_output_method: OutputMethod,
    pub voice_type_delay_ms: u64,
    pub voice_beep_enabled: bool,
    pub voice_beep_volume: f32,
    pub voice_reminder_interval_s: f32,
    pub restore_clipboard_after_paste: bool,
    pub wheel_hotkey: String,
    pub wheel_warp_mouse: bool,
    pub wheel_rmb_selects_parent: bool,
    pub start_minimized: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            voice_model: "large-v3-turbo-q5_0".to_string(),
            voice_hotkey: "F9".to_string(),
            voice_hotkey_mode: HotkeyMode::Hold,
            voice_language: "en".to_string(),
            voice_beam_size: 1,
            voice_input_device: None,
            voice_output_method: OutputMethod::TypeAndClipboard,
            voice_type_delay_ms: 2,
            voice_beep_enabled: true,
            voice_beep_volume: 0.08,
            voice_reminder_interval_s: 5.0,
            restore_clipboard_after_paste: false,
            wheel_hotkey: "Control+Alt+Space".to_string(),
            wheel_warp_mouse: true,
            wheel_rmb_selects_parent: true,
            start_minimized: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptEntry {
    pub timestamp: String,
    pub raw_text: String,
    pub final_text: String,
    pub duration_s: f32,
    pub inserted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityLogEntry {
    pub timestamp: String,
    pub category: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegacyStatus {
    pub antimicrox_running: bool,
    pub kando_running: bool,
    pub voice_py_running: bool,
    pub any_running: bool,
}

pub struct RuntimeState {
    pub settings: RwLock<AppSettings>,
    pub profile: RwLock<crate::gamepad::ControllerProfile>,
    pub menus: RwLock<crate::wheel::KandoMenuFile>,
    pub aliases: RwLock<crate::aliases::AliasConfig>,
    pub compiled_aliases: RwLock<crate::aliases::CompiledAliases>,
    pub transcripts: RwLock<VecDeque<TranscriptEntry>>,
    pub logs: RwLock<VecDeque<ActivityLogEntry>>,

    pub mapper_active: AtomicBool,
    pub f9_hook_active: AtomicBool,
    pub wheel_open: AtomicBool,
    pub voice_recording: AtomicBool,
    pub voice_transcribing: AtomicBool,
    pub shortcut_builder_active: AtomicBool,
    pub model_loaded: AtomicBool,
    pub controller_connected: AtomicBool,
}

pub type SharedState = Arc<RuntimeState>;

pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("ControllerMark2")
}

pub fn external_mappings_path() -> Option<PathBuf> {
    external_root_file("mappings.json")
}

pub fn external_voice_shortcuts_path() -> Option<PathBuf> {
    external_root_file("voice_shortcuts.json")
}

fn external_root_file(name: &str) -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        let p = cwd.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(ws) = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent() {
        let p = ws.join(name);
        if p.is_file() || ws.is_dir() {
            return Some(p);
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join(name)))
}

pub fn models_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("ControllerMark2")
        .join("models")
}

pub fn model_filename(preset: &str) -> &'static str {
    match preset {
        "large-v3-turbo-q5_0" => "ggml-large-v3-turbo-q5_0.bin",
        "small-q5_1" => "ggml-small-q5_1.bin",
        "small" => "ggml-small.bin",
        "base.en" => "ggml-base.en.bin",
        "tiny.en" => "ggml-tiny.en.bin",
        _ => "ggml-small-q5_1.bin",
    }
}

pub fn resolve_model_path(preset: &str) -> Option<PathBuf> {
    let fname = model_filename(preset);
    let local = models_dir().join(fname);
    if local.is_file() {
        return Some(local);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let side = dir.join("models").join(fname);
            if side.is_file() {
                return Some(side);
            }
        }
    }
    let dev_models = PathBuf::from(r"D:\controller mark2\models").join(fname);
    if dev_models.is_file() {
        return Some(dev_models);
    }
    None
}

fn ensure_seeded_file(path: &PathBuf, default_content: &str) -> Result<String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if path.is_file() {
        Ok(fs::read_to_string(path).with_context(|| format!("reading {:?}", path))?)
    } else {
        fs::write(path, default_content).with_context(|| format!("seeding {:?}", path))?;
        Ok(default_content.to_string())
    }
}

impl RuntimeState {
    pub fn load_or_init(legacy: &LegacyStatus) -> Result<Self> {
        let dir = config_dir();
        fs::create_dir_all(&dir)?;
        fs::create_dir_all(models_dir())?;

        let settings_path = dir.join("settings.json");
        let settings: AppSettings = if settings_path.is_file() {
            serde_json::from_str(&fs::read_to_string(&settings_path)?)
                .unwrap_or_default()
        } else {
            let def = AppSettings::default();
            fs::write(&settings_path, serde_json::to_string_pretty(&def)?)?;
            def
        };

        let profile_path = dir.join("profile.json");
        let ext_path = external_mappings_path();
        let profile = if let Some(ref ep) = ext_path.as_ref().filter(|p| p.is_file()) {
            let parsed = serde_json::from_str(&fs::read_to_string(ep)?)
                .unwrap_or_else(|_| crate::gamepad::ControllerProfile::default_daily_driver());
            let _ = fs::write(&profile_path, serde_json::to_string_pretty(&parsed)?);
            parsed
        } else if profile_path.is_file() {
            let parsed: crate::gamepad::ControllerProfile =
                serde_json::from_str(&fs::read_to_string(&profile_path)?)
                    .unwrap_or_else(|_| crate::gamepad::ControllerProfile::default_daily_driver());
            if let Some(ref ep) = ext_path {
                let _ = fs::write(ep, serde_json::to_string_pretty(&parsed)?);
            }
            parsed
        } else {
            let def = crate::gamepad::ControllerProfile::default_daily_driver();
            let json = serde_json::to_string_pretty(&def)?;
            fs::write(&profile_path, &json)?;
            if let Some(ref ep) = ext_path {
                let _ = fs::write(ep, &json);
            }
            def
        };

        let menus_raw = ensure_seeded_file(&dir.join("menus.json"), DEFAULT_MENUS_JSON)?;
        let menus: crate::wheel::KandoMenuFile = serde_json::from_str(&menus_raw)
            .unwrap_or_else(|_| serde_json::from_str(DEFAULT_MENUS_JSON).expect("valid default menus.json"));

        let alias_raw = ensure_seeded_file(&dir.join("alias.json"), DEFAULT_ALIAS_JSON)?;
        let aliases: crate::aliases::AliasConfig = serde_json::from_str(&alias_raw)
            .unwrap_or_else(|_| serde_json::from_str(DEFAULT_ALIAS_JSON).expect("valid default alias.json"));
        let compiled = crate::aliases::CompiledAliases::compile(&aliases);

        let mapper_start = !legacy.antimicrox_running;
        let f9_start = !legacy.voice_py_running;

        let state = Self {
            settings: RwLock::new(settings),
            profile: RwLock::new(profile),
            menus: RwLock::new(menus),
            aliases: RwLock::new(aliases),
            compiled_aliases: RwLock::new(compiled),
            transcripts: RwLock::new(VecDeque::with_capacity(50)),
            logs: RwLock::new(VecDeque::with_capacity(150)),
            mapper_active: AtomicBool::new(mapper_start),
            f9_hook_active: AtomicBool::new(f9_start),
            wheel_open: AtomicBool::new(false),
            voice_recording: AtomicBool::new(false),
            voice_transcribing: AtomicBool::new(false),
            shortcut_builder_active: AtomicBool::new(false),
            model_loaded: AtomicBool::new(false),
            controller_connected: AtomicBool::new(false),
        };

        if legacy.any_running {
            state.push_log_internal(
                "system",
                "Legacy Controller v1 process detected; live mapper paused safely until you click 'Activate Mark 2'.",
            );
        } else {
            state.push_log_internal("system", "Controller Mark 2 initialized in active mode.");
        }

        Ok(state)
    }

    pub fn save_settings(&self) -> Result<()> {
        let path = config_dir().join("settings.json");
        let s = self.settings.read();
        fs::write(path, serde_json::to_string_pretty(&*s)?)?;
        Ok(())
    }

    pub fn save_profile(&self) -> Result<()> {
        let path = config_dir().join("profile.json");
        let p = self.profile.read();
        let json = serde_json::to_string_pretty(&*p)?;
        fs::write(path, &json)?;
        if let Some(ep) = external_mappings_path() {
            let _ = fs::write(ep, &json);
        }
        Ok(())
    }

    pub fn save_menus(&self) -> Result<()> {
        let path = config_dir().join("menus.json");
        let m = self.menus.read();
        fs::write(path, serde_json::to_string_pretty(&*m)?)?;
        Ok(())
    }

    pub fn save_aliases(&self) -> Result<()> {
        let path = config_dir().join("alias.json");
        let a = self.aliases.read();
        fs::write(path, serde_json::to_string_pretty(&*a)?)?;
        Ok(())
    }

    pub fn push_log_internal(&self, category: &str, message: impl Into<String>) -> ActivityLogEntry {
        let entry = ActivityLogEntry {
            timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
            category: category.to_string(),
            message: message.into(),
        };
        let mut logs = self.logs.write();
        if logs.len() >= 150 {
            logs.pop_front();
        }
        logs.push_back(entry.clone());
        entry
    }

    pub fn log_and_emit(&self, app: &AppHandle, category: &str, message: impl Into<String>) {
        let entry = self.push_log_internal(category, message);
        let _ = app.emit("activity-log", &entry);
    }

    pub fn add_transcript(&self, app: &AppHandle, entry: TranscriptEntry) {
        {
            let mut list = self.transcripts.write();
            if list.len() >= 50 {
                list.pop_front();
            }
            list.push_back(entry.clone());
        }
        let _ = app.emit("transcript-added", &entry);
    }

    pub fn set_mapper_active(&self, active: bool) {
        self.mapper_active.store(active, Ordering::SeqCst);
    }
}
