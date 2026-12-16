use crate::config::{models_dir, resolve_model_path, HotkeyMode, SharedState, TranscriptEntry};
use crate::{input_sim, wheel};
use anyhow::{anyhow, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use futures_util::StreamExt;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f32::consts::PI;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState};

#[cfg(windows)]
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, WPARAM};
#[cfg(windows)]
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_F9, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU,
    VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN,
    WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceHudPayload {
    pub phase: String, // "listening" | "transcribing" | "inserted" | "error" | "idle"
    pub text: String,
    pub elapsed_s: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDownloadProgress {
    pub preset: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub done: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPresetInfo {
    pub id: String,
    pub label: String,
    pub filename: String,
    pub size_mb: u32,
    pub installed: bool,
    pub loaded: bool,
}

struct CachedWhisper {
    path: PathBuf,
    _ctx: WhisperContext,
    state: WhisperState,
}

struct WarmInput {
    dev_name: Option<String>,
    actual_dev_name: Option<String>,
    stream: cpal::Stream,
    samples: Arc<Mutex<Vec<f32>>>,
    capture_gate: Arc<AtomicBool>,
    sample_rate: u32,
}

unsafe impl Send for WarmInput {}

static MODEL_CACHE: OnceLock<Mutex<Option<CachedWhisper>>> = OnceLock::new();
static CUE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static WARM_INPUT: OnceLock<Mutex<Option<WarmInput>>> = OnceLock::new();
static REC_SESSION: OnceLock<Mutex<Option<ActiveRecording>>> = OnceLock::new();
static VOICE_TX: OnceLock<Sender<VoiceCmd>> = OnceLock::new();
static LAYER_TOAST_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn model_cache() -> &'static Mutex<Option<CachedWhisper>> {
    MODEL_CACHE.get_or_init(|| Mutex::new(None))
}

fn cue_lock() -> &'static Mutex<()> {
    CUE_LOCK.get_or_init(|| Mutex::new(()))
}

fn warm_input() -> &'static Mutex<Option<WarmInput>> {
    WARM_INPUT.get_or_init(|| Mutex::new(None))
}

fn rec_session() -> &'static Mutex<Option<ActiveRecording>> {
    REC_SESSION.get_or_init(|| Mutex::new(None))
}

struct ActiveRecording {
    samples: Arc<Mutex<Vec<f32>>>,
    capture_gate: Arc<AtomicBool>,
    sample_rate: u32,
    started_at: Instant,
    stop_flag: Arc<AtomicBool>,
    shortcut_mode: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum CueKind {
    Start,
    Recording,
    Stop,
    Error,
}

fn cue_pattern(kind: CueKind) -> &'static [(f32, f32)] {
    match kind {
        CueKind::Start => &[(880.0, 0.07), (0.0, 0.03), (1175.0, 0.09)],
        CueKind::Recording => &[(1046.0, 0.055)],
        CueKind::Stop => &[(1175.0, 0.07), (0.0, 0.03), (660.0, 0.11)],
        CueKind::Error => &[(220.0, 0.12), (0.0, 0.04), (220.0, 0.12)],
    }
}

fn render_cue(kind: CueKind, sample_rate: u32, volume: f32) -> Vec<f32> {
    let mut out = Vec::new();
    let vol = volume.clamp(0.0, 1.0);
    if vol <= 0.0 {
        return out;
    }
    for &(freq, dur_s) in cue_pattern(kind) {
        if dur_s <= 0.0 {
            continue;
        }
        let frames = ((sample_rate as f32) * dur_s).round().max(1.0) as usize;
        if freq <= 0.0 {
            out.extend(std::iter::repeat(0.0).take(frames));
            continue;
        }
        let fade_frames = (frames / 2).min(((sample_rate as f32) * 0.01) as usize);
        for i in 0..frames {
            let t = (i as f32) / (sample_rate as f32);
            let mut s = (2.0 * PI * freq * t).sin() * vol;
            if fade_frames > 0 {
                if i < fade_frames {
                    s *= (i as f32) / (fade_frames as f32);
                } else if i >= frames - fade_frames {
                    s *= ((frames - 1 - i) as f32) / (fade_frames as f32);
                }
            }
            out.push(s);
        }
    }
    out
}

pub fn play_cue(kind: CueKind, enabled: bool, volume: f32) {
    if !enabled || volume <= 0.0 {
        return;
    }
    thread::spawn(move || {
        let _guard = cue_lock().lock();
        let host = cpal::default_host();
        let Some(dev) = host.default_output_device() else {
            eprintln!("play_cue: no default output device");
            return;
        };
        let Ok(def_cfg) = dev.default_output_config() else {
            eprintln!("play_cue: failed to get default output config");
            return;
        };
        let sr = def_cfg.sample_rate().0;
        let channels = def_cfg.channels() as usize;
        let fmt = def_cfg.sample_format();
        let mono = render_cue(kind, sr, volume);
        if mono.is_empty() {
            return;
        }
        let total_frames = mono.len();
        let max_wait_ms = ((total_frames as f64 / sr as f64) * 1000.0) as u64 + 250;
        let pos = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let pos_cb = pos.clone();
        let cfg: StreamConfig = def_cfg.into();

        let stream = match fmt {
            SampleFormat::F32 => dev.build_output_stream(
                &cfg,
                move |data: &mut [f32], _| {
                    let mut idx = pos_cb.load(Ordering::Relaxed);
                    for frame in data.chunks_mut(channels) {
                        let v = mono.get(idx).copied().unwrap_or(0.0);
                        idx += 1;
                        for ch in frame {
                            *ch = v;
                        }
                    }
                    pos_cb.store(idx, Ordering::Relaxed);
                },
                |err| eprintln!("play_cue stream error: {err}"),
                None,
            ),
            SampleFormat::I16 => dev.build_output_stream(
                &cfg,
                move |data: &mut [i16], _| {
                    let mut idx = pos_cb.load(Ordering::Relaxed);
                    for frame in data.chunks_mut(channels) {
                        let v = (mono.get(idx).copied().unwrap_or(0.0) * 32767.0) as i16;
                        idx += 1;
                        for ch in frame {
                            *ch = v;
                        }
                    }
                    pos_cb.store(idx, Ordering::Relaxed);
                },
                |err| eprintln!("play_cue stream error: {err}"),
                None,
            ),
            SampleFormat::I32 => dev.build_output_stream(
                &cfg,
                move |data: &mut [i32], _| {
                    let mut idx = pos_cb.load(Ordering::Relaxed);
                    for frame in data.chunks_mut(channels) {
                        let v = (mono.get(idx).copied().unwrap_or(0.0) * 2_147_483_647.0) as i32;
                        idx += 1;
                        for ch in frame {
                            *ch = v;
                        }
                    }
                    pos_cb.store(idx, Ordering::Relaxed);
                },
                |err| eprintln!("play_cue stream error: {err}"),
                None,
            ),
            SampleFormat::U16 => dev.build_output_stream(
                &cfg,
                move |data: &mut [u16], _| {
                    let mut idx = pos_cb.load(Ordering::Relaxed);
                    for frame in data.chunks_mut(channels) {
                        let s = mono.get(idx).copied().unwrap_or(0.0);
                        let v = ((s * 0.5 + 0.5).clamp(0.0, 1.0) * 65535.0) as u16;
                        idx += 1;
                        for ch in frame {
                            *ch = v;
                        }
                    }
                    pos_cb.store(idx, Ordering::Relaxed);
                },
                |err| eprintln!("play_cue stream error: {err}"),
                None,
            ),
            other => {
                eprintln!("play_cue: unsupported sample format {other:?}");
                return;
            }
        };

        match stream {
            Ok(stream) => {
                if let Err(e) = stream.play() {
                    eprintln!("play_cue: stream.play failed: {e}");
                    return;
                }
                let start = Instant::now();
                let target = total_frames + (sr as usize / 20);
                while pos.load(Ordering::Relaxed) < target
                    && start.elapsed() < Duration::from_millis(max_wait_ms)
                {
                    thread::sleep(Duration::from_millis(15));
                }
            }
            Err(e) => eprintln!("play_cue: build_output_stream failed: {e}"),
        }
    });
}

pub fn list_input_devices() -> Vec<String> {
    let host = cpal::default_host();
    let Ok(devs) = host.input_devices() else {
        return vec![];
    };
    devs.filter_map(|d| d.name().ok()).collect()
}

pub fn list_model_presets(state: &SharedState) -> Vec<ModelPresetInfo> {
    let active_preset = state.settings.read().voice_model.clone();
    let loaded = state.model_loaded.load(Ordering::Relaxed);
    let presets = [
        (
            "large-v3-turbo-q5_0",
            "Whisper Large V3 Turbo (Q5_0 Best)",
            "ggml-large-v3-turbo-q5_0.bin",
            574,
        ),
        ("small-q5_1", "Whisper Small (Q5_1 Fast)", "ggml-small-q5_1.bin", 190),
        ("small", "Whisper Small (Full FP16)", "ggml-small.bin", 488),
        ("base.en", "Whisper Base.en (Ultra Fast)", "ggml-base.en.bin", 148),
        ("tiny.en", "Whisper Tiny.en (Instant)", "ggml-tiny.en.bin", 78),
    ];
    presets
        .into_iter()
        .map(|(id, label, filename, size_mb)| ModelPresetInfo {
            id: id.to_string(),
            label: label.to_string(),
            filename: filename.to_string(),
            size_mb,
            installed: resolve_model_path(id).is_some(),
            loaded: loaded && active_preset == id,
        })
        .collect()
}

pub fn model_download_url(preset: &str) -> &'static str {
    match preset {
        "large-v3-turbo-q5_0" => "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin",
        "small-q5_1" => "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin",
        "small" => "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin",
        "base.en" => "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin",
        "tiny.en" => "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.en.bin",
        _ => "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin",
    }
}

pub async fn download_model(app: AppHandle, state: SharedState, preset: String) -> Result<PathBuf> {
    let fname = crate::config::model_filename(&preset);
    let dir = models_dir();
    fs::create_dir_all(&dir)?;
    let final_path = dir.join(fname);
    let tmp_path = dir.join(format!("{fname}.part"));
    let url = model_download_url(&preset);

    state.log_and_emit(&app, "voice", format!("Downloading {fname}..."));
    let client = reqwest::Client::new();
    let resp = client.get(url).send().await?.error_for_status()?;
    let total = resp.content_length().unwrap_or(0);
    let mut file = fs::File::create(&tmp_path)?;
    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;
    let mut last_emit = Instant::now();

    while let Some(chunk) = stream.next().await {
        let bytes = chunk?;
        file.write_all(&bytes)?;
        downloaded += bytes.len() as u64;
        if last_emit.elapsed() >= Duration::from_millis(120) {
            last_emit = Instant::now();
            let pct = if total > 0 {
                (downloaded as f64 / total as f64) * 100.0
            } else {
                0.0
            };
            let _ = app.emit(
                "model-download-progress",
                ModelDownloadProgress {
                    preset: preset.clone(),
                    downloaded_bytes: downloaded,
                    total_bytes: total,
                    percent: pct,
                    done: false,
                    error: None,
                },
            );
        }
    }
    file.flush()?;
    drop(file);
    fs::rename(&tmp_path, &final_path)?;

    let _ = app.emit(
        "model-download-progress",
        ModelDownloadProgress {
            preset: preset.clone(),
            downloaded_bytes: downloaded,
            total_bytes: total.max(downloaded),
            percent: 100.0,
            done: true,
            error: None,
        },
    );
    state.log_and_emit(&app, "voice", format!("Downloaded {fname} cleanly."));
    preload_model_async(app, state);
    Ok(final_path)
}

#[cfg(windows)]
fn detect_nvidia_vulkan_device() -> Option<i32> {
    use std::ffi::c_void;
    use windows::core::{s, w};
    use windows::Win32::Foundation::FreeLibrary;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    #[repr(C)]
    struct VkInstanceCreateInfo {
        s_type: u32,
        p_next: *const c_void,
        flags: u32,
        p_application_info: *const c_void,
        enabled_layer_count: u32,
        pp_enabled_layer_names: *const *const u8,
        enabled_extension_count: u32,
        pp_enabled_extension_names: *const *const u8,
    }

    type FnCreateInstance = unsafe extern "system" fn(*const VkInstanceCreateInfo, *const c_void, *mut *mut c_void) -> i32;
    type FnDestroyInstance = unsafe extern "system" fn(*mut c_void, *const c_void);
    type FnEnumDevices = unsafe extern "system" fn(*mut c_void, *mut u32, *mut *mut c_void) -> i32;
    type FnGetProps = unsafe extern "system" fn(*mut c_void, *mut u8);

    unsafe {
        let Ok(lib) = LoadLibraryW(w!("vulkan-1.dll")) else {
            return None;
        };
        let result = (|| -> Option<i32> {
            let p_create = GetProcAddress(lib, s!("vkCreateInstance"))?;
            let p_destroy = GetProcAddress(lib, s!("vkDestroyInstance"))?;
            let p_enum = GetProcAddress(lib, s!("vkEnumeratePhysicalDevices"))?;
            let p_props = GetProcAddress(lib, s!("vkGetPhysicalDeviceProperties"))?;

            let vk_create: FnCreateInstance = std::mem::transmute(p_create);
            let vk_destroy: FnDestroyInstance = std::mem::transmute(p_destroy);
            let vk_enum: FnEnumDevices = std::mem::transmute(p_enum);
            let vk_props: FnGetProps = std::mem::transmute(p_props);

            let ci = VkInstanceCreateInfo {
                s_type: 1, // VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO
                p_next: std::ptr::null(),
                flags: 0,
                p_application_info: std::ptr::null(),
                enabled_layer_count: 0,
                pp_enabled_layer_names: std::ptr::null(),
                enabled_extension_count: 0,
                pp_enabled_extension_names: std::ptr::null(),
            };
            let mut instance: *mut c_void = std::ptr::null_mut();
            if vk_create(&ci, std::ptr::null(), &mut instance) != 0 || instance.is_null() {
                return None;
            }

            let mut count: u32 = 0;
            let mut found = None;
            if vk_enum(instance, &mut count, std::ptr::null_mut()) == 0 && count > 0 {
                let mut devs = vec![std::ptr::null_mut(); count as usize];
                if vk_enum(instance, &mut count, devs.as_mut_ptr()) == 0 {
                    // VkPhysicalDeviceProperties is <= 824 bytes; vendorID is at byte offset 8
                    let mut props = [0u8; 1024];
                    for (idx, &dev) in devs.iter().enumerate() {
                        if dev.is_null() {
                            continue;
                        }
                        vk_props(dev, props.as_mut_ptr());
                        let vendor_id = u32::from_le_bytes(props[8..12].try_into().unwrap_or([0; 4]));
                        if vendor_id == 0x10DE {
                            found = Some(idx as i32);
                            break;
                        }
                    }
                }
            }
            vk_destroy(instance, std::ptr::null());
            found
        })();
        let _ = FreeLibrary(lib);
        result
    }
}

fn safe_whisper_ctx_params() -> WhisperContextParameters<'static> {
    let mut params = WhisperContextParameters::default();
    params.flash_attn(true);
    #[cfg(windows)]
    {
        if let Some(_gpu_idx) = detect_nvidia_vulkan_device() {
            params.use_gpu(true);
            // ggml_vulkan enumerates the discrete NVIDIA GPU at index 0 on this system
            // even when raw vkEnumeratePhysicalDevices lists an iGPU first.
            params.gpu_device(0);
        } else {
            // AMD Radeon 780M proprietary Vulkan driver can throw an uncaught C++ exception
            // inside ggml_vulkan on battery/iGPU mode; fall back to safe CPU inference.
            params.use_gpu(false);
        }
    }
    params
}

pub fn ensure_model_loaded(state: &SharedState) -> Result<()> {
    let preset = state.settings.read().voice_model.clone();
    let Some(path) = resolve_model_path(&preset) else {
        return Err(anyhow!(
            "Whisper model '{preset}' is not downloaded yet. Open Voice STT tab to download it."
        ));
    };

    let mut guard = model_cache().lock();
    if let Some(cached) = guard.as_ref() {
        if cached.path == path {
            state.model_loaded.store(true, Ordering::SeqCst);
            return Ok(());
        }
    }

    let ctx = WhisperContext::new_with_params(
        path.to_str().ok_or_else(|| anyhow!("invalid model path"))?,
        safe_whisper_ctx_params(),
    )
    .map_err(|e| anyhow!("failed to load Whisper model: {e}"))?;
    let wstate = ctx
        .create_state()
        .map_err(|e| anyhow!("create whisper state: {e}"))?;

    *guard = Some(CachedWhisper {
        path,
        _ctx: ctx,
        state: wstate,
    });
    state.model_loaded.store(true, Ordering::SeqCst);
    Ok(())
}

pub fn preload_model_async(app: AppHandle, state: SharedState) {
    thread::spawn(move || {
        if let Err(err) = ensure_model_loaded(&state) {
            state.model_loaded.store(false, Ordering::SeqCst);
            state.log_and_emit(&app, "voice", format!("Whisper preload skipped: {err}"));
        } else {
            state.log_and_emit(&app, "voice", "Whisper model loaded in memory and ready.");
            let _ = app.emit("voice-model-status", true);
        }
    });
}

pub fn resample_to_16khz(input: &[f32], src_rate: u32) -> Vec<f32> {
    if input.is_empty() || src_rate == 0 {
        return Vec::new();
    }
    if src_rate == 16_000 {
        return input.to_vec();
    }
    let ratio = (src_rate as f64) / 16_000.0;
    let out_len = ((input.len() as f64) / ratio).floor() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = (i as f64) * ratio;
        let idx = pos.floor() as usize;
        let frac = (pos - idx as f64) as f32;
        let s0 = input.get(idx).copied().unwrap_or(0.0);
        let s1 = input.get(idx + 1).copied().unwrap_or(s0);
        out.push(s0 + (s1 - s0) * frac);
    }
    out
}

fn trim_silence_16k(samples: &[f32]) -> &[f32] {
    if samples.is_empty() {
        return samples;
    }
    const CHUNK: usize = 160; // 10ms at 16 kHz
    const PAD: usize = 2400;  // 150ms margin around speech
    const RMS_THOLD: f32 = 0.008;
    const PEAK_THOLD: f32 = 0.02;

    let mut first_active: Option<usize> = None;
    let mut last_active: usize = 0;
    for (idx, chunk) in samples.chunks(CHUNK).enumerate() {
        let mut sum_sq = 0.0f32;
        let mut peak = 0.0f32;
        for &s in chunk {
            let a = s.abs();
            if a > peak {
                peak = a;
            }
            sum_sq += s * s;
        }
        let rms = (sum_sq / chunk.len() as f32).sqrt();
        if rms >= RMS_THOLD || peak >= PEAK_THOLD {
            let start = idx * CHUNK;
            if first_active.is_none() {
                first_active = Some(start);
            }
            last_active = (start + chunk.len()).min(samples.len());
        }
    }

    let Some(first) = first_active else {
        return &[];
    };
    let start = first.saturating_sub(PAD);
    let end = (last_active + PAD).min(samples.len());
    &samples[start..end]
}

fn shortcut_initial_prompt() -> String {
    let mut base = vec![
        "press".to_string(),
        "capital".to_string(),
        "control".to_string(),
        "ctrl".to_string(),
        "shift".to_string(),
        "alt".to_string(),
        "win".to_string(),
        "escape".to_string(),
        "caps lock".to_string(),
        "tab".to_string(),
        "enter".to_string(),
        "space".to_string(),
        "backspace".to_string(),
        "delete".to_string(),
        "F1".to_string(),
        "F2".to_string(),
        "F3".to_string(),
        "F4".to_string(),
        "F5".to_string(),
        "F6".to_string(),
        "F7".to_string(),
        "F8".to_string(),
        "F9".to_string(),
        "F10".to_string(),
        "F11".to_string(),
        "F12".to_string(),
        "0".to_string(),
        "1".to_string(),
        "2".to_string(),
        "3".to_string(),
        "4".to_string(),
        "5".to_string(),
        "6".to_string(),
        "7".to_string(),
        "8".to_string(),
        "9".to_string(),
        "at sign".to_string(),
        "at symbol".to_string(),
        "comma".to_string(),
        "period".to_string(),
        "slash".to_string(),
        "backslash".to_string(),
        "question mark".to_string(),
        "exclamation mark".to_string(),
        "hashtag".to_string(),
        "hash".to_string(),
        "dollar".to_string(),
        "percent".to_string(),
        "ampersand".to_string(),
        "asterisk".to_string(),
        "underscore".to_string(),
        "dash".to_string(),
        "minus".to_string(),
        "equals".to_string(),
        "plus".to_string(),
        "open paren".to_string(),
        "close paren".to_string(),
    ];
    if let Some(path) = crate::config::external_voice_shortcuts_path() {
        if let Ok(json) = fs::read_to_string(path) {
            if let Ok(file) = serde_json::from_str::<VoiceShortcutFile>(&json) {
                let mut keys: Vec<String> = file
                    .shortcuts
                    .keys()
                    .filter(|k| {
                        let low = k.to_lowercase();
                        !low.contains("exit")
                            && !low.starts_with("ctrl ")
                            && !low.starts_with("windows ")
                            && !low.starts_with("window ")
                    })
                    .cloned()
                    .collect();
                keys.sort();
                base.extend(keys);
            }
        }
    }
    format!("Voice shortcuts: {}.", base.join(", "))
}

pub fn run_whisper_inference(
    state: &SharedState,
    audio_16k: &[f32],
    shortcut_mode: bool,
) -> Result<String> {
    let trimmed_audio = trim_silence_16k(audio_16k);
    if trimmed_audio.is_empty() {
        return Ok(String::new());
    }
    ensure_model_loaded(state)?;
    let (beam_size, lang, prompt) = {
        let s = state.settings.read();
        let a = state.aliases.read();
        let p = if shortcut_mode {
            Some(shortcut_initial_prompt())
        } else {
            a.combined_prompt()
        };
        (s.voice_beam_size, s.voice_language.clone(), p)
    };

    let mut guard = model_cache().lock();
    let cached = guard
        .as_mut()
        .ok_or_else(|| anyhow!("Whisper model not cached"))?;
    let wstate = &mut cached.state;

    let strategy = if beam_size <= 1 {
        SamplingStrategy::Greedy { best_of: 1 }
    } else {
        SamplingStrategy::BeamSearch {
            beam_size,
            patience: -1.0,
        }
    };

    let mut params = FullParams::new(strategy);
    let threads = thread::available_parallelism()
        .map(|n| n.get().min(8) as i32)
        .unwrap_or(4);
    params.set_n_threads(threads);
    params.set_no_context(true);
    params.set_single_segment(trimmed_audio.len() <= 16_000 * 28);
    params.set_suppress_blank(true);
    params.set_suppress_nst(true);
    params.set_no_speech_thold(0.6);
    if shortcut_mode {
        params.set_max_tokens(6);
    }
    // Scale encoder audio context to actual clip length (1 frame = 20ms = 320 samples at 16 kHz)
    // with generous tail padding to avoid edge repetition loops while staying much faster than 1500.
    let enc_frames = ((trimmed_audio.len() / 320) as i32 + 128 + 63) / 64 * 64;
    if enc_frames < 1408 {
        params.set_audio_ctx(enc_frames.max(256));
    }
    if !lang.trim().is_empty() && lang != "auto" {
        params.set_language(Some(lang.trim()));
    }
    if let Some(ref p) = prompt {
        params.set_initial_prompt(p);
    }
    params.set_print_special(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    params.set_no_timestamps(true);

    wstate
        .full(params, trimmed_audio)
        .map_err(|e| anyhow!("whisper inference failed: {e}"))?;

    let mut parts = Vec::new();
    for seg in wstate.as_iter() {
        let txt = seg.to_string();
        let trimmed = txt.trim();
        if trimmed.is_empty()
            || trimmed == "[BLANK_AUDIO]"
            || trimmed.eq_ignore_ascii_case("(blank audio)")
        {
            continue;
        }
        parts.push(trimmed.to_string());
    }
    Ok(collapse_repetition_loops(parts.join(" ").trim()))
}

fn collapse_repetition_loops(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() < 3 {
        return text.trim().to_string();
    }
    let mut out: Vec<&str> = Vec::with_capacity(words.len());
    let mut i = 0;
    while i < words.len() {
        let mut collapsed = false;
        let max_p = (words.len() - i) / 3;
        for p in 1..=max_p.min(16) {
            let pat = &words[i..i + p];
            let mut count = 1usize;
            while i + (count + 1) * p <= words.len()
                && &words[i + count * p..i + (count + 1) * p] == pat
            {
                count += 1;
            }
            if count >= 3 {
                out.extend_from_slice(pat);
                i += count * p;
                // Drop any truncated partial copy (even mid-word) of `pat` at the tail of a loop
                let rem = words.len() - i;
                if rem > 0
                    && rem < p
                    && (0..rem).all(|k| {
                        words[i + k] == pat[k] || (k == rem - 1 && pat[k].starts_with(words[i + k]))
                    })
                {
                    i = words.len();
                }
                collapsed = true;
                break;
            }
        }
        if !collapsed {
            out.push(words[i]);
            i += 1;
        }
    }
    out.join(" ")
}

fn show_voice_hud(app: &AppHandle, payload: &VoiceHudPayload) {
    let _ = app.emit_to("voice-hud", "voice-hud-state", payload);
    if let Some(win) = app.get_webview_window("voice-hud") {
        #[cfg(windows)]
        {
            if let Ok(Some(mon)) = win.primary_monitor() {
                let scale = mon.scale_factor();
                let mp = mon.position();
                let ms = mon.size();
                let hud_w = (360.0 * scale) as i32;
                let hud_h = (76.0 * scale) as i32;
                let x = mp.x + (ms.width as i32 - hud_w) / 2;
                let y = mp.y + ms.height as i32 - hud_h - (88.0 * scale) as i32;
                let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
            }
        }
        let _ = win.set_always_on_top(true);
        let _ = win.show();
    }
    let _ = app.emit_to("voice-hud", "voice-hud-state", payload);
}

fn hide_voice_hud(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("voice-hud") {
        let _ = win.hide();
    }
}

pub fn show_layer_toast(app: &AppHandle, state: &SharedState, new_layer: u8) {
    if state.voice_recording.load(Ordering::Relaxed)
        || state.voice_transcribing.load(Ordering::Relaxed)
        || state.shortcut_builder_active.load(Ordering::Relaxed)
    {
        return;
    }
    let seq = LAYER_TOAST_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    let text = if new_layer == 2 {
        "Layer 1 → Layer 2".to_string()
    } else {
        "Layer 2 → Layer 1".to_string()
    };
    show_voice_hud(
        app,
        &VoiceHudPayload {
            phase: "layer".into(),
            text,
            elapsed_s: new_layer as f32,
        },
    );
    let app_w = app.clone();
    let state_w = state.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(900));
        if LAYER_TOAST_SEQ.load(Ordering::SeqCst) == seq
            && !state_w.voice_recording.load(Ordering::Relaxed)
            && !state_w.voice_transcribing.load(Ordering::Relaxed)
            && !state_w.shortcut_builder_active.load(Ordering::Relaxed)
        {
            hide_voice_hud(&app_w);
        }
    });
}

fn ensure_warm_input(preferred_dev: &Option<String>) -> std::result::Result<(), String> {
    let host = cpal::default_host();
    let device = preferred_dev
        .as_deref()
        .and_then(|name| {
            host.input_devices()
                .ok()
                .and_then(|mut ds| ds.find(|d| d.name().ok().as_deref() == Some(name)))
        })
        .or_else(|| host.default_input_device())
        .ok_or_else(|| "No audio input microphone found.".to_string())?;
    let actual_name = device.name().ok();

    let mut guard = warm_input().lock();
    if let Some(w) = guard.as_ref() {
        if &w.dev_name == preferred_dev && w.actual_dev_name == actual_name {
            return Ok(());
        }
    }

    let def_cfg = device
        .default_input_config()
        .map_err(|_| "Failed to query microphone format.".to_string())?;

    let sr = def_cfg.sample_rate().0;
    let channels = def_cfg.channels() as usize;
    let fmt = def_cfg.sample_format();
    let samples = Arc::new(Mutex::new(Vec::<f32>::with_capacity(sr as usize * 15)));
    let capture_gate = Arc::new(AtomicBool::new(false));
    let samples_cb = samples.clone();
    let gate_cb = capture_gate.clone();
    let cfg: StreamConfig = def_cfg.into();

    let stream = match fmt {
        SampleFormat::F32 => device.build_input_stream(
            &cfg,
            move |data: &[f32], _| {
                if !gate_cb.load(Ordering::Relaxed) {
                    return;
                }
                let mut buf = samples_cb.lock();
                for frame in data.chunks(channels) {
                    let sum: f32 = frame.iter().copied().sum();
                    buf.push(sum / channels.max(1) as f32);
                }
            },
            |_| {},
            None,
        ),
        SampleFormat::I16 => device.build_input_stream(
            &cfg,
            move |data: &[i16], _| {
                if !gate_cb.load(Ordering::Relaxed) {
                    return;
                }
                let mut buf = samples_cb.lock();
                for frame in data.chunks(channels) {
                    let sum: f32 = frame.iter().map(|&s| s as f32 / 32768.0).sum();
                    buf.push(sum / channels.max(1) as f32);
                }
            },
            |_| {},
            None,
        ),
        SampleFormat::U16 => device.build_input_stream(
            &cfg,
            move |data: &[u16], _| {
                if !gate_cb.load(Ordering::Relaxed) {
                    return;
                }
                let mut buf = samples_cb.lock();
                for frame in data.chunks(channels) {
                    let sum: f32 = frame
                        .iter()
                        .map(|&s| (s as f32 - 32768.0) / 32768.0)
                        .sum();
                    buf.push(sum / channels.max(1) as f32);
                }
            },
            |_| {},
            None,
        ),
        _ => return Err("Unsupported microphone sample format.".to_string()),
    }
    .map_err(|_| "Failed to open microphone input stream.".to_string())?;

    let _ = stream.pause();
    *guard = Some(WarmInput {
        dev_name: preferred_dev.clone(),
        actual_dev_name: actual_name,
        stream,
        samples,
        capture_gate,
        sample_rate: sr,
    });
    Ok(())
}

fn start_recording(app: &AppHandle, state: &SharedState, source: &str, shortcut_mode: bool) {
    {
        let guard = rec_session().lock();
        if guard.is_some() {
            return;
        }
    }

    let (preferred_dev, beep_en, beep_vol, reminder_s) = {
        let s = state.settings.read();
        (
            s.voice_input_device.clone(),
            s.voice_beep_enabled,
            s.voice_beep_volume,
            s.voice_reminder_interval_s,
        )
    };

    state.voice_recording.store(true, Ordering::SeqCst);
    play_cue(CueKind::Start, beep_en, beep_vol);
    let app_hud = app.clone();
    let src_hud = source.to_string();
    thread::spawn(move || {
        show_voice_hud(
            &app_hud,
            &VoiceHudPayload {
                phase: "listening".into(),
                text: format!("Listening ({src_hud})..."),
                elapsed_s: 0.0,
            },
        );
    });

    if let Err(err_msg) = ensure_warm_input(&preferred_dev) {
        state.voice_recording.store(false, Ordering::SeqCst);
        hide_voice_hud(app);
        play_cue(CueKind::Error, beep_en, beep_vol);
        state.log_and_emit(app, "voice", err_msg);
        return;
    }

    let mut play_ok = {
        let guard = warm_input().lock();
        let w = guard.as_ref().unwrap();
        w.samples.lock().clear();
        w.capture_gate.store(true, Ordering::SeqCst);
        w.stream.play().is_ok()
    };

    if !play_ok {
        *warm_input().lock() = None;
        if ensure_warm_input(&preferred_dev).is_ok() {
            let guard = warm_input().lock();
            if let Some(w) = guard.as_ref() {
                w.samples.lock().clear();
                w.capture_gate.store(true, Ordering::SeqCst);
                play_ok = w.stream.play().is_ok();
            }
        }
    }

    if !play_ok {
        if let Some(w) = warm_input().lock().as_ref() {
            w.capture_gate.store(false, Ordering::SeqCst);
        }
        state.voice_recording.store(false, Ordering::SeqCst);
        hide_voice_hud(app);
        play_cue(CueKind::Error, beep_en, beep_vol);
        state.log_and_emit(app, "voice", "Failed to start microphone capture.");
        return;
    }

    let (samples, capture_gate, sr) = {
        let guard = warm_input().lock();
        let w = guard.as_ref().unwrap();
        (w.samples.clone(), w.capture_gate.clone(), w.sample_rate)
    };

    let stop_flag = Arc::new(AtomicBool::new(false));
    {
        let mut guard = rec_session().lock();
        *guard = Some(ActiveRecording {
            samples,
            capture_gate,
            sample_rate: sr,
            started_at: Instant::now(),
            stop_flag: stop_flag.clone(),
            shortcut_mode,
        });
    }

    state.log_and_emit(app, "voice", format!("Listening ({source})..."));

    let app_timer = app.clone();
    let state_timer = state.clone();
    thread::spawn(move || {
        let start = Instant::now();
        let mut next_beep = if reminder_s > 0.0 {
            Some(Instant::now() + Duration::from_secs_f32(reminder_s))
        } else {
            None
        };
        while !stop_flag.load(Ordering::Relaxed)
            && state_timer.voice_recording.load(Ordering::Relaxed)
        {
            thread::sleep(Duration::from_millis(80));
            if stop_flag.load(Ordering::Relaxed) {
                break;
            }
            let elapsed = start.elapsed().as_secs_f32();
            let _ = app_timer.emit_to(
                "voice-hud",
                "voice-hud-state",
                &VoiceHudPayload {
                    phase: "listening".into(),
                    text: "Listening...".into(),
                    elapsed_s: elapsed,
                },
            );
            if let Some(nb) = next_beep {
                if Instant::now() >= nb {
                    let s = state_timer.settings.read();
                    play_cue(CueKind::Recording, s.voice_beep_enabled, s.voice_beep_volume);
                    next_beep = Some(Instant::now() + Duration::from_secs_f32(reminder_s));
                }
            }
        }
    });
}

fn stop_and_transcribe(app: &AppHandle, state: &SharedState) {
    let active = { rec_session().lock().take() };
    state.voice_recording.store(false, Ordering::SeqCst);
    let Some(active) = active else {
        return;
    };
    active.stop_flag.store(true, Ordering::Relaxed);

    let duration_s = active.started_at.elapsed().as_secs_f32();
    let (is_hold, beep_en, beep_vol, method, delay_ms, restore_clip) = {
        let s = state.settings.read();
        (
            s.voice_hotkey_mode == HotkeyMode::Hold,
            s.voice_beep_enabled,
            s.voice_beep_volume,
            s.voice_output_method,
            s.voice_type_delay_ms,
            s.restore_clipboard_after_paste,
        )
    };

    let raw_samples = active.samples.lock().clone();
    drop(active);

    if (is_hold && duration_s < 0.15) || raw_samples.is_empty() {
        hide_voice_hud(app);
        state.log_and_emit(
            app,
            "voice",
            format!("Recording too short ({duration_s:.2}s); ignored."),
        );
        return;
    }

    play_cue(CueKind::Stop, beep_en, beep_vol);
    state.voice_transcribing.store(true, Ordering::SeqCst);
    show_voice_hud(
        app,
        &VoiceHudPayload {
            phase: "transcribing".into(),
            text: "Transcribing...".into(),
            elapsed_s: duration_s,
        },
    );

    let app_w = app.clone();
    let state_w = state.clone();
    let sr = active_sr_safe(duration_s, raw_samples.len(), state);
    let _ = sr;

    // Wait — we captured sample_rate before dropping `active`? Let's grab it!
    // (Handled cleanly below using a local variable)
    let _ = (app_w, state_w, method, delay_ms, restore_clip);
}

fn active_sr_safe(_dur: f32, _len: usize, _state: &SharedState) -> u32 {
    16000
}

#[derive(Debug, Deserialize)]
struct VoiceShortcutEntry {
    label: String,
    vks: Vec<u16>,
}

#[derive(Debug, Deserialize)]
struct VoiceShortcutFile {
    shortcuts: HashMap<String, VoiceShortcutEntry>,
}

fn normalize_voice_cmd(raw: &str) -> String {
    raw.to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c.is_whitespace() {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn number_word_digit(tok: &str) -> Option<char> {
    match tok {
        "zero" => Some('0'),
        "one" | "won" => Some('1'),
        "two" | "to" | "too" => Some('2'),
        "three" | "tree" => Some('3'),
        "four" | "for" => Some('4'),
        "five" => Some('5'),
        "six" => Some('6'),
        "seven" => Some('7'),
        "eight" | "ate" => Some('8'),
        "nine" => Some('9'),
        _ => None,
    }
}

fn fn_number_word(tok: &str) -> Option<u16> {
    match tok {
        "one" | "won" => Some(1),
        "two" | "to" | "too" => Some(2),
        "three" | "tree" => Some(3),
        "four" | "for" => Some(4),
        "five" => Some(5),
        "six" => Some(6),
        "seven" => Some(7),
        "eight" | "ate" => Some(8),
        "nine" => Some(9),
        "ten" => Some(10),
        "eleven" => Some(11),
        "twelve" => Some(12),
        _ => tok.parse::<u16>().ok().filter(|&n| (1..=24).contains(&n)),
    }
}

fn single_key_vk(tok: &str) -> Option<(String, u16)> {
    let pair = match tok {
        "control" | "ctrl" => ("Ctrl".to_string(), 0xA2),
        "shift" | "shaft" | "sift" => ("Shift".to_string(), 0xA0),
        "alt" | "auto" | "olt" | "ald" => ("Alt".to_string(), 0xA4),
        "win" | "windows" | "window" | "super" => ("Win".to_string(), 0x5B),
        "enter" | "return" => ("Enter".to_string(), 0x0D),
        "escape" | "esc" | "skid" | "askid" => ("Esc".to_string(), 0x1B),
        "tab" => ("Tab".to_string(), 0x09),
        "space" | "spacebar" => ("Space".to_string(), 0x20),
        "backspace" => ("Backspace".to_string(), 0x08),
        "delete" | "del" => ("Del".to_string(), 0x2E),
        "insert" | "ins" => ("Insert".to_string(), 0x2D),
        "capslock" | "caps" => ("CapsLock".to_string(), 0x14),
        "numlock" => ("NumLock".to_string(), 0x90),
        "scrolllock" => ("ScrollLock".to_string(), 0x91),
        "printscreen" | "prtsc" => ("PrintScreen".to_string(), 0x2C),
        "pause" | "break" => ("Pause".to_string(), 0x13),
        "menu" | "apps" => ("Menu".to_string(), 0x5D),
        "up" => ("Up".to_string(), 0x26),
        "down" => ("Down".to_string(), 0x28),
        "left" => ("Left".to_string(), 0x25),
        "right" => ("Right".to_string(), 0x27),
        "home" => ("Home".to_string(), 0x24),
        "end" => ("End".to_string(), 0x23),
        "pageup" => ("PageUp".to_string(), 0x21),
        "pagedown" => ("PageDown".to_string(), 0x22),
        // Common phonetic letter transcriptions from Whisper
        "doubly" | "double" => ("W".to_string(), b'W' as u16),
        "bee" => ("B".to_string(), b'B' as u16),
        "sea" | "see" => ("C".to_string(), b'C' as u16),
        "dee" => ("D".to_string(), b'D' as u16),
        "ef" => ("F".to_string(), b'F' as u16),
        "gee" => ("G".to_string(), b'G' as u16),
        "aitch" => ("H".to_string(), b'H' as u16),
        "eye" => ("I".to_string(), b'I' as u16),
        "jay" => ("J".to_string(), b'J' as u16),
        "kay" => ("K".to_string(), b'K' as u16),
        "ell" => ("L".to_string(), b'L' as u16),
        "em" => ("M".to_string(), b'M' as u16),
        "en" => ("N".to_string(), b'N' as u16),
        "oh" => ("O".to_string(), b'O' as u16),
        "pea" => ("P".to_string(), b'P' as u16),
        "cue" | "queue" => ("Q".to_string(), b'Q' as u16),
        "are" => ("R".to_string(), b'R' as u16),
        "ess" => ("S".to_string(), b'S' as u16),
        "tee" => ("T".to_string(), b'T' as u16),
        "you" => ("U".to_string(), b'U' as u16),
        "vee" => ("V".to_string(), b'V' as u16),
        "ex" => ("X".to_string(), b'X' as u16),
        "why" => ("Y".to_string(), b'Y' as u16),
        "zee" | "zed" => ("Z".to_string(), b'Z' as u16),
        _ => {
            if let Some(d) = number_word_digit(tok) {
                return Some((d.to_string(), d as u16));
            }
            if let Some(num) = tok.strip_prefix('f') {
                if let Ok(n) = num.parse::<u16>() {
                    if (1..=24).contains(&n) {
                        return Some((format!("F{n}"), 0x70 + (n - 1)));
                    }
                }
            }
            if tok.len() == 1 {
                let b = tok.as_bytes()[0];
                if b.is_ascii_alphabetic() {
                    let up = (b as char).to_ascii_uppercase();
                    return Some((up.to_string(), up as u16));
                }
                if b.is_ascii_digit() {
                    return Some(((b as char).to_string(), b as u16));
                }
            }
            return None;
        }
    };
    Some((pair.0, pair.1))
}

fn symbol_chord_by_name(phrase: &str) -> Option<(String, Vec<u16>)> {
    let (label, vks): (&str, &[u16]) = match phrase {
        "comma" => (",", &[0xBC]),
        "period" | "dot" | "full stop" => (".", &[0xBE]),
        "slash" | "forward slash" | "forwardslash" | "flash" => ("/", &[0xBF]),
        "backslash" | "back slash" | "backward slash" | "backwards slash" => ("\\", &[0xDC]),
        "semicolon" => (";", &[0xBA]),
        "apostrophe" | "single quote" => ("'", &[0xDE]),
        "open bracket" | "left bracket" | "open square bracket" | "left square bracket" => ("[", &[0xDB]),
        "close bracket" | "right bracket" | "close square bracket" | "right square bracket" => ("]", &[0xDD]),
        "minus" | "dash" | "desh" | "hyphen" => ("-", &[0xBD]),
        "equals" | "equal" | "equal sign" | "equals sign" => ("=", &[0xBB]),
        "backtick" | "grave" | "grave accent" => ("`", &[0xC0]),
        // Shifted US-layout symbols
        "tilde" => ("~", &[0xA0, 0xC0]),
        "exclamation" | "exclamation mark" | "exclamation point" | "bang" => ("!", &[0xA0, b'1' as u16]),
        "at"
        | "at sign"
        | "at symbol"
        | "add"
        | "add sign"
        | "at the rate"
        | "at the rate sign"
        | "at rate"
        | "add the red sign"
        | "a direct"
        | "ether"
        | "ether sign" => ("@", &[0xA0, b'2' as u16]),
        "hash"
        | "hashtag"
        | "hash tag"
        | "pass tag"
        | "past tag"
        | "pound"
        | "pound sign"
        | "number sign" => ("#", &[0xA0, b'3' as u16]),
        "dollar" | "dollar sign" => ("$", &[0xA0, b'4' as u16]),
        "percent" | "percent sign" => ("%", &[0xA0, b'5' as u16]),
        "caret" => ("^", &[0xA0, b'6' as u16]),
        "ampersand" | "and sign" => ("&", &[0xA0, b'7' as u16]),
        "asterisk" | "star" | "star sign" => ("*", &[0xA0, b'8' as u16]),
        "open paren" | "left paren" | "open parenthesis" | "left parenthesis" => ("(", &[0xA0, b'9' as u16]),
        "close paren" | "right paren" | "close parenthesis" | "right parenthesis" => (")", &[0xA0, b'0' as u16]),
        "underscore" | "under score" | "underline" | "under line" => ("_", &[0xA0, 0xBD]),
        "plus" | "plus sign" => ("+", &[0xA0, 0xBB]),
        "open brace" | "left brace" | "open curly brace" | "left curly brace" => ("{", &[0xA0, 0xDB]),
        "close brace" | "right brace" | "close curly brace" | "right curly brace" => ("}", &[0xA0, 0xDD]),
        "pipe" | "vertical bar" => ("|", &[0xA0, 0xDC]),
        "colon" | "full colon" => (":", &[0xA0, 0xBA]),
        "quote" | "double quote" | "quotation mark" => ("\"", &[0xA0, 0xDE]),
        "less than" | "less than sign" | "left angle bracket" | "open angle bracket" => ("<", &[0xA0, 0xBC]),
        "greater than" | "greater than sign" | "right angle bracket" | "close angle bracket" => (">", &[0xA0, 0xBE]),
        "question" | "question mark" | "questionmark" => ("?", &[0xA0, 0xBF]),
        _ => return None,
    };
    Some((label.to_string(), vks.to_vec()))
}

fn raw_symbol_chord(ch: char) -> Option<(String, Vec<u16>)> {
    let name = match ch {
        ',' => "comma",
        '.' => "period",
        '/' => "slash",
        '\\' => "backslash",
        ';' => "semicolon",
        '\'' => "apostrophe",
        '[' => "open bracket",
        ']' => "close bracket",
        '-' => "minus",
        '=' => "equals",
        '`' => "backtick",
        '~' => "tilde",
        '!' => "exclamation",
        '@' => "at",
        '#' => "hash",
        '$' => "dollar",
        '%' => "percent",
        '^' => "caret",
        '&' => "ampersand",
        '*' => "asterisk",
        '(' => "open paren",
        ')' => "close paren",
        '_' => "underscore",
        '+' => "plus",
        '{' => "open brace",
        '}' => "close brace",
        '|' => "pipe",
        ':' => "colon",
        '"' => "quote",
        '<' => "less than",
        '>' => "greater than",
        '?' => "question",
        _ => return None,
    };
    symbol_chord_by_name(name)
}

fn parse_single_press_command(norm: &str, raw_text: &str) -> Option<(String, Vec<u16>)> {
    let raw_trimmed = raw_text.trim();
    if let Some(raw_rest) = raw_trimmed
        .strip_prefix("press ")
        .or_else(|| raw_trimmed.strip_prefix("Press "))
    {
        let r = raw_rest.trim();
        let mut chars = r.chars();
        if let (Some(ch), None) = (chars.next(), chars.next()) {
            if let Some(sym) = raw_symbol_chord(ch) {
                return Some(sym);
            }
        }
    }

    let rest = norm.strip_prefix("press ")?;
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    if tokens.is_empty() {
        return None;
    }
    if tokens.len() == 2 && matches!(tokens[0], "capital" | "uppercase" | "cap") {
        if let Some((lbl, vk)) = single_key_vk(tokens[1]) {
            if lbl.len() == 1 && lbl.as_bytes()[0].is_ascii_alphabetic() {
                return Some((format!("Capital {lbl}"), vec![0xA0, vk]));
            }
        }
        return None;
    }
    if tokens.len() == 3
        && matches!(tokens[0], "capital" | "uppercase" | "cap")
        && tokens[1] == "double"
        && matches!(tokens[2], "u" | "you")
    {
        return Some(("Capital W".into(), vec![0xA0, b'W' as u16]));
    }
    if tokens.len() == 2 && tokens[0] == "double" && matches!(tokens[1], "u" | "you") {
        return Some(("W".into(), vec![b'W' as u16]));
    }
    if tokens.len() == 2 && matches!(tokens[0], "f" | "ef") {
        if let Some(n) = fn_number_word(tokens[1]) {
            return Some((format!("F{n}"), vec![0x70 + (n - 1)]));
        }
    }
    if tokens.len() == 2 {
        match (tokens[0], tokens[1]) {
            ("page", "up") => return Some(("PageUp".into(), vec![0x21])),
            ("page", "down") => return Some(("PageDown".into(), vec![0x22])),
            ("caps", "lock") | ("cap", "lock") => return Some(("CapsLock".into(), vec![0x14])),
            ("num", "lock") => return Some(("NumLock".into(), vec![0x90])),
            ("scroll", "lock") => return Some(("ScrollLock".into(), vec![0x91])),
            ("print", "screen") => return Some(("PrintScreen".into(), vec![0x2C])),
            ("context", "menu") => return Some(("Menu".into(), vec![0x5D])),
            _ => {}
        }
    }
    if let Some(sym) = symbol_chord_by_name(rest) {
        return Some(sym);
    }
    // Disallow multiple combinations in press functionality: only 1 key allowed
    if tokens.len() != 1 {
        return None;
    }
    let (label, vk) = single_key_vk(tokens[0])?;
    Some((label, vec![vk]))
}

fn normalize_shortcut_phonetics(norm: &str) -> String {
    let tokens: Vec<&str> = norm.split_whitespace().collect();
    let mut out = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        if i + 1 < tokens.len() && tokens[i] == "double" && matches!(tokens[i + 1], "u" | "you") {
            out.push("w".to_string());
            i += 2;
            continue;
        }
        if i + 1 < tokens.len() && matches!(tokens[i], "f" | "ef") {
            if let Some(n) = fn_number_word(tokens[i + 1]) {
                out.push(format!("f{n}"));
                i += 2;
                continue;
            }
        }
        if i + 1 < tokens.len() && matches!(tokens[i], "caps" | "cap") && tokens[i + 1] == "lock" {
            out.push("capslock".to_string());
            i += 2;
            continue;
        }
        let mapped = match tokens[i] {
            "auto" | "olt" | "ald" => "alt",
            "shaft" | "sift" => "shift",
            "when" | "wind" => "win",
            "skid" | "askid" => "escape",
            "doubly" => "w",
            "bee" => "b",
            "sea" | "see" => "c",
            "dee" => "d",
            "ef" => "f",
            "gee" => "g",
            "aitch" => "h",
            "eye" => "i",
            "jay" => "j",
            "kay" => "k",
            "ell" => "l",
            "em" => "m",
            "en" => "n",
            "oh" => "o",
            "pea" => "p",
            "cue" | "queue" => "q",
            "are" => "r",
            "ess" => "s",
            "tee" => "t",
            "you" => "u",
            "vee" => "v",
            "ex" => "x",
            "why" => "y",
            "zee" | "zed" => "z",
            "zero" => "0",
            "one" | "won" => "1",
            "two" => "2",
            "three" | "tree" => "3",
            "four" => "4",
            "five" => "5",
            "six" => "6",
            "seven" => "7",
            "eight" | "ate" => "8",
            "nine" => "9",
            other => other,
        };
        out.push(mapped.to_string());
        i += 1;
    }
    out.join(" ")
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    let mut prev: Vec<usize> = (0..=b_bytes.len()).collect();
    let mut curr = vec![0usize; b_bytes.len() + 1];
    for (i, &ca) in a_bytes.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b_bytes.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b_bytes.len()]
}

fn strip_shortcut_filler(s: &str) -> &str {
    for prefix in [
        "run shortcut ",
        "shortcut ",
        "open ",
        "launch ",
        "start ",
        "run ",
        "do ",
        "hit ",
        "trigger ",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            return rest;
        }
    }
    s
}

fn resolve_shortcut_phrase(norm: &str, raw_text: &str) -> Option<(String, Vec<u16>)> {
    if norm.is_empty() {
        return None;
    }
    if let Some(press) = parse_single_press_command(norm, raw_text) {
        return Some(press);
    }
    let phon = normalize_shortcut_phonetics(norm);
    if phon != norm {
        if let Some(press) = parse_single_press_command(&phon, raw_text) {
            return Some(press);
        }
    }
    let path = crate::config::external_voice_shortcuts_path()?;
    let json = fs::read_to_string(path).ok()?;
    let file: VoiceShortcutFile = serde_json::from_str(&json).ok()?;

    let candidates = [
        norm,
        strip_shortcut_filler(norm),
        phon.as_str(),
        strip_shortcut_filler(phon.as_str()),
    ];

    for candidate in candidates {
        for (k, entry) in &file.shortcuts {
            if normalize_voice_cmd(k) == candidate && !entry.vks.is_empty() {
                return Some((entry.label.clone(), entry.vks.clone()));
            }
        }
    }

    // Fuzzy fallback for small Whisper transcription glitches
    let mut best: Option<(usize, String, Vec<u16>)> = None;
    let mut tied = false;
    for candidate in candidates {
        if candidate.len() < 4 {
            continue;
        }
        let max_dist = if candidate.len() >= 8 { 2 } else { 1 };
        for (k, entry) in &file.shortcuts {
            if entry.vks.is_empty() {
                continue;
            }
            let kn = normalize_voice_cmd(k);
            if kn.len().abs_diff(candidate.len()) > max_dist {
                continue;
            }
            let dist = edit_distance(candidate, &kn);
            if dist <= max_dist {
                match &best {
                    None => {
                        best = Some((dist, entry.label.clone(), entry.vks.clone()));
                        tied = false;
                    }
                    Some((best_d, best_lbl, _)) => {
                        if dist < *best_d {
                            best = Some((dist, entry.label.clone(), entry.vks.clone()));
                            tied = false;
                        } else if dist == *best_d && *best_lbl != entry.label {
                            tied = true;
                        }
                    }
                }
            }
        }
    }
    if !tied {
        if let Some((_, lbl, vks)) = best {
            return Some((lbl, vks));
        }
    }
    None
}

fn collapse_repeated_phrase(norm: &str) -> String {
    let words: Vec<&str> = norm.split_whitespace().collect();
    let n = words.len();
    for period in 1..=(n / 2) {
        if words[..period] == words[period..(period * 2).min(n)] {
            return words[..period].join(" ");
        }
    }
    norm.to_string()
}

fn resolve_voice_shortcut(raw_text: &str) -> Option<(String, Vec<u16>)> {
    let norm = normalize_voice_cmd(raw_text);
    if let Some(hit) = resolve_shortcut_phrase(&norm, raw_text) {
        return Some(hit);
    }
    let collapsed = collapse_repeated_phrase(&norm);
    if collapsed != norm {
        if let Some(hit) = resolve_shortcut_phrase(&collapsed, raw_text) {
            return Some(hit);
        }
    }
    if let Some(first_seg) = raw_text.split([',', '.', ';', '\n']).next() {
        let seg_norm = normalize_voice_cmd(first_seg);
        if !seg_norm.is_empty() && seg_norm != norm {
            return resolve_shortcut_phrase(&seg_norm, first_seg);
        }
    }
    None
}

fn stop_and_transcribe_impl(app: &AppHandle, state: &SharedState) {
    let active = { rec_session().lock().take() };
    state.voice_recording.store(false, Ordering::SeqCst);
    let Some(active) = active else {
        return;
    };
    active.stop_flag.store(true, Ordering::Relaxed);

    let shortcut_mode = active.shortcut_mode;
    let duration_s = active.started_at.elapsed().as_secs_f32();
    let src_rate = active.sample_rate;
    active.capture_gate.store(false, Ordering::SeqCst);
    if let Some(w) = warm_input().lock().as_ref() {
        let _ = w.stream.pause();
    }
    let raw_samples = std::mem::take(&mut *active.samples.lock());
    drop(active);

    let (is_hold, beep_en, beep_vol, method, delay_ms, restore_clip) = {
        let s = state.settings.read();
        (
            s.voice_hotkey_mode == HotkeyMode::Hold,
            s.voice_beep_enabled,
            s.voice_beep_volume,
            s.voice_output_method,
            s.voice_type_delay_ms,
            s.restore_clipboard_after_paste,
        )
    };

    if (is_hold && duration_s < 0.15) || raw_samples.is_empty() {
        hide_voice_hud(app);
        state.log_and_emit(
            app,
            "voice",
            format!("Recording too short ({duration_s:.2}s); ignored."),
        );
        return;
    }

    play_cue(CueKind::Stop, beep_en, beep_vol);
    state.voice_transcribing.store(true, Ordering::SeqCst);
    show_voice_hud(
        app,
        &VoiceHudPayload {
            phase: "transcribing".into(),
            text: "Transcribing...".into(),
            elapsed_s: duration_s,
        },
    );

    let app_w = app.clone();
    let state_w = state.clone();
    thread::spawn(move || {
        let audio_16k = resample_to_16khz(&raw_samples, src_rate);
        match run_whisper_inference(&state_w, &audio_16k, shortcut_mode) {
            Ok(raw_text) => {
                if shortcut_mode {
                    if let Some((label, vks)) = resolve_voice_shortcut(&raw_text) {
                        input_sim::send_vk_chord(&vks);
                        state_w.log_and_emit(
                            &app_w,
                            "voice",
                            format!("Shortcut ({duration_s:.1}s): {label} [from: {raw_text}]"),
                        );
                        show_voice_hud(
                            &app_w,
                            &VoiceHudPayload {
                                phase: "inserted".into(),
                                text: format!("Shortcut: {label}"),
                                elapsed_s: duration_s,
                            },
                        );
                        thread::sleep(Duration::from_millis(1200));
                        if !state_w.voice_recording.load(Ordering::Relaxed) {
                            hide_voice_hud(&app_w);
                        }
                    } else {
                        state_w.log_and_emit(
                            &app_w,
                            "voice",
                            format!("Shortcut discarded (no match): {raw_text}"),
                        );
                        show_voice_hud(
                            &app_w,
                            &VoiceHudPayload {
                                phase: "error".into(),
                                text: "No matching shortcut".into(),
                                elapsed_s: duration_s,
                            },
                        );
                        thread::sleep(Duration::from_millis(1200));
                        if !state_w.voice_recording.load(Ordering::Relaxed) {
                            hide_voice_hud(&app_w);
                        }
                    }
                } else {
                    let final_text = state_w.compiled_aliases.read().apply(&raw_text);
                    if final_text.is_empty() {
                        state_w.log_and_emit(&app_w, "voice", "No speech detected.");
                        hide_voice_hud(&app_w);
                    } else {
                        let inserted = input_sim::insert_transcript(
                            &final_text,
                            method,
                            delay_ms,
                            restore_clip,
                        );
                        state_w.add_transcript(
                            &app_w,
                            TranscriptEntry {
                                timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                                raw_text,
                                final_text: final_text.clone(),
                                duration_s,
                                inserted,
                            },
                        );
                        state_w.log_and_emit(
                            &app_w,
                            "voice",
                            format!("Dictated ({duration_s:.1}s): {final_text}"),
                        );
                        show_voice_hud(
                            &app_w,
                            &VoiceHudPayload {
                                phase: "inserted".into(),
                                text: final_text,
                                elapsed_s: duration_s,
                            },
                        );
                        thread::sleep(Duration::from_millis(1400));
                        if !state_w.voice_recording.load(Ordering::Relaxed) {
                            hide_voice_hud(&app_w);
                        }
                    }
                }
            }
            Err(err) => {
                play_cue(CueKind::Error, beep_en, beep_vol);
                state_w.log_and_emit(&app_w, "voice", format!("STT error: {err}"));
                show_voice_hud(
                    &app_w,
                    &VoiceHudPayload {
                        phase: "error".into(),
                        text: err.to_string(),
                        elapsed_s: duration_s,
                    },
                );
                thread::sleep(Duration::from_millis(2200));
                if !state_w.voice_recording.load(Ordering::Relaxed) {
                    hide_voice_hud(&app_w);
                }
            }
        }
        state_w.voice_transcribing.store(false, Ordering::SeqCst);
    });
}

#[derive(Debug)]
enum VoiceCmd {
    Press(String, bool),
    Release,
    ShortcutToggle,
    ShortcutConfirm,
    ShortcutUndo,
    ShortcutCancel,
    ToggleWheel,
    WheelNav(isize),
    WheelActivate,
    WheelBack,
    WheelClose,
}

#[derive(Default)]
struct ShortcutBuilderState {
    active: bool,
    keys: Vec<(String, u16)>,
    stop_flag: Option<Arc<AtomicBool>>,
}

static SHORTCUT_BUILDER: OnceLock<Mutex<ShortcutBuilderState>> = OnceLock::new();

fn shortcut_builder() -> &'static Mutex<ShortcutBuilderState> {
    SHORTCUT_BUILDER.get_or_init(|| Mutex::new(ShortcutBuilderState::default()))
}

fn is_modifier_vk(vk: u16) -> bool {
    matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

fn format_builder_hud(keys: &[(String, u16)]) -> String {
    if keys.is_empty() {
        return "Shortcut: speak key…".to_string();
    }
    let joined = keys
        .iter()
        .map(|(lbl, _)| lbl.as_str())
        .collect::<Vec<_>>()
        .join(" + ");
    if keys.last().is_some_and(|(_, vk)| is_modifier_vk(*vk)) {
        format!("{joined} +")
    } else {
        joined
    }
}

fn parse_builder_tokens(raw_text: &str) -> Vec<(String, u16)> {
    let norm = normalize_voice_cmd(raw_text);
    if norm.is_empty() {
        return Vec::new();
    }
    if let Some((lbl, vks)) = parse_single_press_command(&norm, raw_text) {
        if vks.len() == 1 {
            return vec![(lbl, vks[0])];
        }
        return vks.into_iter().map(|vk| (vk_to_label(vk), vk)).collect();
    }
    let phon = normalize_shortcut_phonetics(&norm);
    for candidate in [norm.as_str(), phon.as_str()] {
        if let Some((lbl, vks)) = symbol_chord_by_name(candidate) {
            if vks.len() == 1 {
                return vec![(lbl, vks[0])];
            }
            return vks.into_iter().map(|vk| (vk_to_label(vk), vk)).collect();
        }
    }

    // Check named shortcuts in voice_shortcuts.json (e.g. "close window", "screenshot", "task manager")
    if let Some((_, vks)) = resolve_voice_shortcut(raw_text) {
        return vks.into_iter().map(|vk| (vk_to_label(vk), vk)).collect();
    }

    // Parse space-separated key words (e.g. "windows", "shift", "win shift s", "4", "v")
    let mut tokens: Vec<&str> = phon.split_whitespace().collect();
    tokens.dedup();
    let mut out: Vec<(String, u16)> = Vec::new();
    let mut has_non_mod = false;
    let mut i = 0;
    while i < tokens.len() {
        if i + 1 < tokens.len() {
            let two = format!("{} {}", tokens[i], tokens[i + 1]);
            if let Some((lbl, vks)) = symbol_chord_by_name(&two) {
                if vks.len() == 1 {
                    if !has_non_mod || is_modifier_vk(vks[0]) {
                        has_non_mod |= !is_modifier_vk(vks[0]);
                        out.push((lbl, vks[0]));
                    }
                } else if !has_non_mod {
                    has_non_mod = true;
                    out.extend(vks.into_iter().map(|vk| (vk_to_label(vk), vk)));
                }
                i += 2;
                continue;
            }
        }
        if let Some((lbl, vk)) = single_key_vk(tokens[i]) {
            if is_modifier_vk(vk) {
                out.push((lbl, vk));
            } else if !has_non_mod {
                has_non_mod = true;
                out.push((lbl, vk));
            }
        } else if let Some((_, vks)) = symbol_chord_by_name(tokens[i]) {
            if !has_non_mod {
                has_non_mod = true;
                out.extend(vks.into_iter().map(|vk| (vk_to_label(vk), vk)));
            }
        }
        i += 1;
    }
    out.dedup_by_key(|(_, vk)| *vk);
    out
}

fn push_builder_keys(keys: &mut Vec<(String, u16)>, additions: Vec<(String, u16)>) -> bool {
    let mut changed = false;
    for (lbl, vk) in additions {
        if is_modifier_vk(vk) && keys.iter().any(|(_, existing)| *existing == vk) {
            continue;
        }
        keys.push((lbl, vk));
        changed = true;
    }
    changed
}

fn update_builder_hud(app: &AppHandle, keys: &[(String, u16)]) {
    show_voice_hud(
        app,
        &VoiceHudPayload {
            phase: "shortcut".into(),
            text: format_builder_hud(keys),
            elapsed_s: 0.0,
        },
    );
}

fn stop_shortcut_builder_stream(state: &SharedState) {
    state.shortcut_builder_active.store(false, Ordering::SeqCst);
    let mut sb = shortcut_builder().lock();
    sb.active = false;
    if let Some(flag) = sb.stop_flag.take() {
        flag.store(true, Ordering::SeqCst);
    }
    sb.keys.clear();
    drop(sb);
    if let Some(w) = warm_input().lock().as_ref() {
        w.capture_gate.store(false, Ordering::SeqCst);
        let _ = w.stream.pause();
        w.samples.lock().clear();
    }
}

fn start_shortcut_builder(app: &AppHandle, state: &SharedState) {
    if state.voice_recording.load(Ordering::SeqCst) || state.voice_transcribing.load(Ordering::SeqCst) {
        return;
    }
    let (beep_en, beep_vol, preferred_dev) = {
        let s = state.settings.read();
        (s.voice_beep_enabled, s.voice_beep_volume, s.voice_input_device.clone())
    };
    if let Err(e) = ensure_warm_input(&preferred_dev) {
        state.log_and_emit(app, "voice", format!("Shortcut builder audio error: {e}"));
        play_cue(CueKind::Error, beep_en, beep_vol);
        return;
    }
    let (samples, capture_gate, src_rate) = {
        let mut guard = warm_input().lock();
        let Some(w) = guard.as_mut() else {
            return;
        };
        w.samples.lock().clear();
        w.capture_gate.store(true, Ordering::SeqCst);
        let _ = w.stream.play();
        (Arc::clone(&w.samples), Arc::clone(&w.capture_gate), w.sample_rate)
    };

    let stop_flag = Arc::new(AtomicBool::new(false));
    {
        let mut sb = shortcut_builder().lock();
        sb.active = true;
        sb.keys.clear();
        sb.stop_flag = Some(Arc::clone(&stop_flag));
    }
    state.shortcut_builder_active.store(true, Ordering::SeqCst);
    play_cue(CueKind::Start, beep_en, beep_vol);
    update_builder_hud(app, &[]);
    state.log_and_emit(app, "voice", "Shortcut builder started (tap Enter to run, Back to undo).");

    let app_w = app.clone();
    let state_w = state.clone();
    thread::spawn(move || {
        let pre_roll_max = ((src_rate as usize) * 160) / 1000;
        let max_utt_samples = ((src_rate as usize) * 2500) / 1000;
        let mut pre_roll: Vec<f32> = Vec::new();
        let mut utt: Vec<f32> = Vec::new();
        let mut speaking = false;
        let mut silent_ms: u64 = 0;

        while !stop_flag.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(40));
            if stop_flag.load(Ordering::Relaxed) {
                break;
            }
            let chunk = {
                let mut g = samples.lock();
                if g.is_empty() {
                    Vec::new()
                } else {
                    std::mem::take(&mut *g)
                }
            };
            if chunk.is_empty() {
                continue;
            }

            let mut sum_sq = 0.0f32;
            let mut peak = 0.0f32;
            for &s in &chunk {
                let a = s.abs();
                if a > peak {
                    peak = a;
                }
                sum_sq += s * s;
            }
            let rms = (sum_sq / chunk.len() as f32).sqrt();
            let active_speech = rms >= 0.012 || peak >= 0.03;

            if !speaking {
                if active_speech {
                    speaking = true;
                    silent_ms = 0;
                    utt.clear();
                    utt.extend_from_slice(&pre_roll);
                    utt.extend_from_slice(&chunk);
                    pre_roll.clear();
                } else {
                    pre_roll.extend_from_slice(&chunk);
                    if pre_roll.len() > pre_roll_max {
                        let excess = pre_roll.len() - pre_roll_max;
                        pre_roll.drain(..excess);
                    }
                }
            } else {
                utt.extend_from_slice(&chunk);
                if active_speech {
                    silent_ms = 0;
                } else {
                    silent_ms += 40;
                }
                if silent_ms >= 300 || utt.len() >= max_utt_samples {
                    let clip = std::mem::take(&mut utt);
                    speaking = false;
                    silent_ms = 0;
                    {
                        let sb = shortcut_builder().lock();
                        if sb.active {
                            let label = if sb.keys.is_empty() {
                                "Checking…".to_string()
                            } else {
                                format!("{} …", format_builder_hud(&sb.keys))
                            };
                            show_voice_hud(
                                &app_w,
                                &VoiceHudPayload {
                                    phase: "transcribing".into(),
                                    text: label,
                                    elapsed_s: 0.0,
                                },
                            );
                        }
                    }
                    let audio_16k = resample_to_16khz(&clip, src_rate);
                    if let Ok(raw_text) = run_whisper_inference(&state_w, &audio_16k, true) {
                        if stop_flag.load(Ordering::Relaxed) {
                            break;
                        }
                        let parsed = parse_builder_tokens(&raw_text);
                        if !parsed.is_empty() {
                            let mut sb = shortcut_builder().lock();
                            if sb.active && push_builder_keys(&mut sb.keys, parsed) {
                                update_builder_hud(&app_w, &sb.keys);
                                play_cue(CueKind::Recording, beep_en, beep_vol);
                                state_w.log_and_emit(
                                    &app_w,
                                    "voice",
                                    format!("Shortcut key added: {} [from: {raw_text}]", format_builder_hud(&sb.keys)),
                                );
                            } else if sb.active {
                                update_builder_hud(&app_w, &sb.keys);
                            }
                        } else if !raw_text.trim().is_empty() {
                            state_w.log_and_emit(
                                &app_w,
                                "voice",
                                format!("Shortcut builder ignored: {raw_text}"),
                            );
                            show_voice_hud(
                                &app_w,
                                &VoiceHudPayload {
                                    phase: "error".into(),
                                    text: format!("Missed: {}", raw_text.trim()),
                                    elapsed_s: 0.0,
                                },
                            );
                            thread::sleep(Duration::from_millis(550));
                            let sb = shortcut_builder().lock();
                            if sb.active && !stop_flag.load(Ordering::Relaxed) {
                                update_builder_hud(&app_w, &sb.keys);
                            }
                        } else {
                            let sb = shortcut_builder().lock();
                            if sb.active {
                                update_builder_hud(&app_w, &sb.keys);
                            }
                        }
                    } else {
                        let sb = shortcut_builder().lock();
                        if sb.active {
                            update_builder_hud(&app_w, &sb.keys);
                        }
                    }
                    samples.lock().clear();
                }
            }
        }
        capture_gate.store(false, Ordering::SeqCst);
    });
}

fn confirm_shortcut_builder_impl(app: &AppHandle, state: &SharedState) {
    let (keys, beep_en, beep_vol) = {
        let sb = shortcut_builder().lock();
        if !sb.active {
            return;
        }
        let s = state.settings.read();
        (sb.keys.clone(), s.voice_beep_enabled, s.voice_beep_volume)
    };
    stop_shortcut_builder_stream(state);
    if keys.is_empty() {
        play_cue(CueKind::Stop, beep_en, beep_vol);
        hide_voice_hud(app);
        return;
    }
    let label = keys
        .iter()
        .map(|(l, _)| l.as_str())
        .collect::<Vec<_>>()
        .join("+");
    let vks: Vec<u16> = keys.iter().map(|(_, vk)| *vk).collect();
    input_sim::send_vk_chord(&vks);
    play_cue(CueKind::Stop, beep_en, beep_vol);
    state.log_and_emit(app, "voice", format!("Shortcut executed: {label}"));
    show_voice_hud(
        app,
        &VoiceHudPayload {
            phase: "inserted".into(),
            text: format!("Shortcut: {label}"),
            elapsed_s: 0.0,
        },
    );
    let app_w = app.clone();
    let state_w = state.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(1000));
        if !state_w.voice_recording.load(Ordering::Relaxed)
            && !state_w.shortcut_builder_active.load(Ordering::Relaxed)
        {
            hide_voice_hud(&app_w);
        }
    });
}

fn undo_shortcut_builder_impl(app: &AppHandle, state: &SharedState) {
    let mut sb = shortcut_builder().lock();
    if !sb.active {
        return;
    }
    if sb.keys.pop().is_some() {
        update_builder_hud(app, &sb.keys);
        state.log_and_emit(
            app,
            "voice",
            format!("Shortcut builder undo -> {}", format_builder_hud(&sb.keys)),
        );
    }
}

fn cancel_shortcut_builder_impl(app: &AppHandle, state: &SharedState) {
    if !state.shortcut_builder_active.load(Ordering::SeqCst) {
        return;
    }
    let (beep_en, beep_vol) = {
        let s = state.settings.read();
        (s.voice_beep_enabled, s.voice_beep_volume)
    };
    stop_shortcut_builder_stream(state);
    play_cue(CueKind::Stop, beep_en, beep_vol);
    hide_voice_hud(app);
    state.log_and_emit(app, "voice", "Shortcut builder cancelled.");
}

pub fn confirm_shortcut_builder() {
    if let Some(tx) = VOICE_TX.get() {
        let _ = tx.send(VoiceCmd::ShortcutConfirm);
    }
}

pub fn undo_shortcut_builder() {
    if let Some(tx) = VOICE_TX.get() {
        let _ = tx.send(VoiceCmd::ShortcutUndo);
    }
}

pub fn cancel_shortcut_builder() {
    if let Some(tx) = VOICE_TX.get() {
        let _ = tx.send(VoiceCmd::ShortcutCancel);
    }
}

pub fn spawn_voice_worker(app: AppHandle, state: SharedState) {
    let _ = CAPTURE_APP.set(app.clone());
    let (tx, rx) = mpsc::channel::<VoiceCmd>();
    let _ = VOICE_TX.set(tx);
    let _ = stop_and_transcribe; // keep signature clean

    let state_worker = state.clone();
    thread::Builder::new()
        .name("voice-worker".into())
        .spawn(move || {
            for cmd in rx {
                match cmd {
                    VoiceCmd::Press(src, shortcut_mode) => {
                        let mode = state_worker.settings.read().voice_hotkey_mode;
                        if mode == HotkeyMode::Toggle
                            && state_worker.voice_recording.load(Ordering::SeqCst)
                        {
                            stop_and_transcribe_impl(&app, &state_worker);
                        } else {
                            start_recording(&app, &state_worker, &src, shortcut_mode);
                        }
                    }
                    VoiceCmd::Release => {
                        let mode = state_worker.settings.read().voice_hotkey_mode;
                        if mode == HotkeyMode::Hold
                            && state_worker.voice_recording.load(Ordering::SeqCst)
                        {
                            stop_and_transcribe_impl(&app, &state_worker);
                        }
                    }
                    VoiceCmd::ShortcutToggle => {
                        if state_worker.shortcut_builder_active.load(Ordering::SeqCst) {
                            cancel_shortcut_builder_impl(&app, &state_worker);
                        } else {
                            start_shortcut_builder(&app, &state_worker);
                        }
                    }
                    VoiceCmd::ShortcutConfirm => {
                        confirm_shortcut_builder_impl(&app, &state_worker);
                    }
                    VoiceCmd::ShortcutUndo => {
                        undo_shortcut_builder_impl(&app, &state_worker);
                    }
                    VoiceCmd::ShortcutCancel => {
                        cancel_shortcut_builder_impl(&app, &state_worker);
                    }
                    VoiceCmd::ToggleWheel => {
                        wheel::toggle_wheel(&app, &state_worker);
                    }
                    VoiceCmd::WheelNav(delta) => {
                        wheel::step_selection(&app, &state_worker, delta);
                    }
                    VoiceCmd::WheelActivate => {
                        let _ = wheel::activate_selected(&app, &state_worker);
                    }
                    VoiceCmd::WheelBack => {
                        wheel::go_back(&app, &state_worker);
                    }
                    VoiceCmd::WheelClose => {
                        wheel::close_wheel(&app, &state_worker);
                    }
                }
            }
        })
        .expect("spawn voice worker");

    let state_warm = state.clone();
    thread::spawn(move || {
        let dev = state_warm.settings.read().voice_input_device.clone();
        let _ = ensure_warm_input(&dev);
    });

    spawn_keyboard_hook(state);
}

pub fn on_trigger_press(_app: &AppHandle, _state: &SharedState, source: &str) {
    if let Some(tx) = VOICE_TX.get() {
        let _ = tx.send(VoiceCmd::Press(source.to_string(), false));
    }
}

pub fn on_trigger_release(_app: &AppHandle, _state: &SharedState) {
    if let Some(tx) = VOICE_TX.get() {
        let _ = tx.send(VoiceCmd::Release);
    }
}

pub fn on_shortcut_press(_app: &AppHandle, _state: &SharedState, _source: &str) {
    if let Some(tx) = VOICE_TX.get() {
        let _ = tx.send(VoiceCmd::ShortcutToggle);
    }
}

pub fn on_shortcut_release(_app: &AppHandle, _state: &SharedState) {}

#[cfg(windows)]
static HOOK_STATE: OnceLock<SharedState> = OnceLock::new();
#[cfg(windows)]
static HOOK_HANDLE: OnceLock<usize> = OnceLock::new();
#[cfg(windows)]
static SUPPRESSED_DOWN: AtomicBool = AtomicBool::new(false);
#[cfg(windows)]
static CAPTURE_ARMED: AtomicBool = AtomicBool::new(false);
#[cfg(windows)]
static CAPTURE_APP: OnceLock<AppHandle> = OnceLock::new();

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapturedKeyPayload {
    pub vks: Vec<u16>,
    pub label: String,
}

#[derive(Default)]
struct CaptureState {
    held_mods: Vec<u16>,
    mod_used_in_combo: bool,
    suppress_up_vk: Option<u32>,
}

static CAPTURE_STATE: OnceLock<Mutex<CaptureState>> = OnceLock::new();

fn capture_state() -> &'static Mutex<CaptureState> {
    CAPTURE_STATE.get_or_init(|| Mutex::new(CaptureState::default()))
}

pub fn begin_key_capture() {
    #[cfg(windows)]
    {
        let mut st = capture_state().lock();
        st.held_mods.clear();
        st.mod_used_in_combo = false;
        st.suppress_up_vk = None;
        CAPTURE_ARMED.store(true, Ordering::SeqCst);
    }
}

pub fn cancel_key_capture() {
    #[cfg(windows)]
    {
        CAPTURE_ARMED.store(false, Ordering::SeqCst);
        let mut st = capture_state().lock();
        st.held_mods.clear();
        st.mod_used_in_combo = false;
    }
}

#[cfg(windows)]
fn canonical_mod_vk(vk: u32) -> Option<u16> {
    if vk == VK_LCONTROL.0 as u32 || vk == VK_RCONTROL.0 as u32 || vk == VK_CONTROL.0 as u32 {
        Some(0xA2)
    } else if vk == VK_LMENU.0 as u32 || vk == VK_RMENU.0 as u32 || vk == VK_MENU.0 as u32 {
        Some(0xA4)
    } else if vk == VK_LSHIFT.0 as u32 || vk == VK_RSHIFT.0 as u32 || vk == VK_SHIFT.0 as u32 {
        Some(0xA0)
    } else if vk == VK_LWIN.0 as u32 || vk == VK_RWIN.0 as u32 {
        Some(0x5B)
    } else {
        None
    }
}

#[cfg(windows)]
fn vk_to_label(vk: u16) -> String {
    match vk {
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x13 => "Pause".into(),
        0x14 => "CapsLock".into(),
        0x1B => "Esc".into(),
        0x20 => "Space".into(),
        0x21 => "PgUp".into(),
        0x22 => "PgDn".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x2C => "PrtSc".into(),
        0x2D => "Ins".into(),
        0x2E => "Del".into(),
        0x5B | 0x5C => "Win".into(),
        0xA0..=0xA1 | 0x10 => "Shift".into(),
        0xA2..=0xA3 | 0x11 => "Ctrl".into(),
        0xA4..=0xA5 | 0x12 => "Alt".into(),
        0x30..=0x39 => ((vk as u8) as char).to_string(),
        0x41..=0x5A => ((vk as u8) as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0xBA => ";".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        0xDB => "[".into(),
        0xDC => "\\".into(),
        0xDD => "]".into(),
        0xDE => "'".into(),
        _ => format!("VK_{vk:02X}"),
    }
}

#[cfg(windows)]
fn parse_hotkey_vk(spec: &str) -> u32 {
    let lower = spec.trim().to_ascii_lowercase();
    let last = lower.split('+').last().unwrap_or("f9").trim();
    if let Some(num) = last.strip_prefix('f') {
        if let Ok(n) = num.parse::<u32>() {
            if (1..=24).contains(&n) {
                return (VK_F9.0 as u32 - 8) + (n - 1);
            }
        }
    }
    if last == "space" {
        return VK_SPACE.0 as u32;
    }
    if last.len() == 1 {
        let b = last.as_bytes()[0];
        if b.is_ascii_alphanumeric() {
            return b.to_ascii_uppercase() as u32;
        }
    }
    VK_F9.0 as u32
}

#[cfg(windows)]
unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let hhook = HHOOK(HOOK_HANDLE.get().copied().unwrap_or(0) as *mut std::ffi::c_void);
    if code == HC_ACTION as i32 && lparam.0 != 0 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if kb.dwExtraInfo != input_sim::SYNTHETIC_EXTRA_INFO {
            let msg = wparam.0 as u32;
            let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

            // Low-level key capture mode for Controller Button Mapping (intercepts Win, Win+Z, Alt+Tab, etc.)
            if CAPTURE_ARMED.load(Ordering::SeqCst) {
                let mut cs = capture_state().lock();
                if let Some(mod_vk) = canonical_mod_vk(kb.vkCode) {
                    if is_down {
                        if !cs.held_mods.contains(&mod_vk) {
                            cs.held_mods.push(mod_vk);
                        }
                        return LRESULT(1);
                    } else if is_up {
                        cs.held_mods.retain(|&m| m != mod_vk);
                        if !cs.mod_used_in_combo && cs.held_mods.is_empty() {
                            CAPTURE_ARMED.store(false, Ordering::SeqCst);
                            let label = vk_to_label(mod_vk);
                            if let Some(app) = CAPTURE_APP.get() {
                                let app_c = app.clone();
                                thread::spawn(move || {
                                    let _ = app_c.emit(
                                        "key-captured",
                                        CapturedKeyPayload {
                                            vks: vec![mod_vk],
                                            label,
                                        },
                                    );
                                });
                            }
                        }
                        return LRESULT(1);
                    }
                } else if is_down {
                    cs.mod_used_in_combo = true;
                    cs.suppress_up_vk = Some(kb.vkCode);
                    let mut vks = cs.held_mods.clone();
                    let main_vk = kb.vkCode as u16;
                    vks.push(main_vk);
                    let label = vks
                        .iter()
                        .map(|&v| vk_to_label(v))
                        .collect::<Vec<_>>()
                        .join("+");
                    CAPTURE_ARMED.store(false, Ordering::SeqCst);
                    if let Some(app) = CAPTURE_APP.get() {
                        let app_c = app.clone();
                        thread::spawn(move || {
                            let _ = app_c.emit("key-captured", CapturedKeyPayload { vks, label });
                        });
                    }
                    return LRESULT(1);
                }
            } else if is_up {
                let mut cs = capture_state().lock();
                if cs.suppress_up_vk == Some(kb.vkCode) {
                    cs.suppress_up_vk = None;
                    return LRESULT(1);
                }
            }

            if let Some(state) = HOOK_STATE.get() {
                // Enter / Backspace / Escape control the active Shortcut Builder
                if state.shortcut_builder_active.load(Ordering::Relaxed) && is_down {
                    let cmd = match kb.vkCode {
                        0x0D => Some(VoiceCmd::ShortcutConfirm), // Enter
                        0x08 => Some(VoiceCmd::ShortcutUndo),    // Backspace
                        0x1B => Some(VoiceCmd::ShortcutCancel),  // Escape
                        _ => None,
                    };
                    if let Some(c) = cmd {
                        if let Some(tx) = VOICE_TX.get() {
                            let _ = tx.send(c);
                        }
                        return LRESULT(1);
                    }
                }
                // Arrow keys / Enter / Backspace / Escape navigate the open Shortcut Wheel
                if state.wheel_open.load(Ordering::Relaxed) && is_down {
                    let cmd = match kb.vkCode {
                        0x27 | 0x28 => Some(VoiceCmd::WheelNav(1)),  // Right / Down
                        0x25 | 0x26 => Some(VoiceCmd::WheelNav(-1)), // Left / Up
                        0x0D => Some(VoiceCmd::WheelActivate),       // Enter
                        0x08 => Some(VoiceCmd::WheelBack),           // Backspace
                        0x1B => Some(VoiceCmd::WheelClose),          // Escape
                        _ => None,
                    };
                    if let Some(c) = cmd {
                        if let Some(tx) = VOICE_TX.get() {
                            let _ = tx.send(c);
                        }
                        return LRESULT(1);
                    }
                }

                // Global Control+Alt+Space wheel trigger when Mark 2 mapper or F9 hook is active
                if state.mapper_active.load(Ordering::Relaxed)
                    && is_down
                    && kb.vkCode == VK_SPACE.0 as u32
                {
                    let ctrl = (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                    let alt = (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
                    let shift = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                    let win = ((GetAsyncKeyState(VK_LWIN.0 as i32)
                        | GetAsyncKeyState(VK_RWIN.0 as i32))
                        as u16
                        & 0x8000)
                        != 0;
                    if ctrl && alt && !shift && !win {
                        if let Some(tx) = VOICE_TX.get() {
                            let _ = tx.send(VoiceCmd::ToggleWheel);
                        }
                        return LRESULT(1);
                    }
                }

                // Voice Hold/Toggle Hotkey (default F9)
                if state.f9_hook_active.load(Ordering::Relaxed) {
                    let target_vk = parse_hotkey_vk(&state.settings.read().voice_hotkey);
                    if kb.vkCode == target_vk {
                        if is_down {
                            if !SUPPRESSED_DOWN.swap(true, Ordering::SeqCst) {
                                if let Some(tx) = VOICE_TX.get() {
                                    let _ = tx.send(VoiceCmd::Press("F9".into(), false));
                                }
                            }
                            return LRESULT(1);
                        } else if is_up && SUPPRESSED_DOWN.swap(false, Ordering::SeqCst) {
                            if let Some(tx) = VOICE_TX.get() {
                                let _ = tx.send(VoiceCmd::Release);
                            }
                            return LRESULT(1);
                        }
                    }
                }
            }
        }
    }
    CallNextHookEx(hhook, code, wparam, lparam)
}

#[cfg(windows)]
fn spawn_keyboard_hook(state: SharedState) {
    let _ = HOOK_STATE.set(state);
    thread::Builder::new()
        .name("ll-keyboard-hook".into())
        .spawn(|| unsafe {
            let hmod = GetModuleHandleW(None).unwrap_or(HMODULE(std::ptr::null_mut()));
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), hmod, 0);
            if let Ok(hh) = hook {
                let _ = HOOK_HANDLE.set(hh.0 as usize);
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = UnhookWindowsHookEx(hh);
            } else {
                eprintln!("SetWindowsHookExW(WH_KEYBOARD_LL) failed: {:?}", hook.err());
            }
        })
        .expect("spawn keyboard hook thread");
}

#[cfg(not(windows))]
fn spawn_keyboard_hook(_state: SharedState) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_48k_to_16k() {
        let src = vec![0.5f32; 48_000];
        let dst = resample_to_16khz(&src, 48_000);
        assert_eq!(dst.len(), 16_000);
        assert!((dst[0] - 0.5).abs() < 1e-4);
    }

    #[test]
    fn layer2_press_numbers_modifiers_symbols_and_phonetics() {
        assert_eq!(
            parse_single_press_command("press two", "press two"),
            Some(("2".into(), vec![b'2' as u16]))
        );
        assert_eq!(
            parse_single_press_command("press to", "press to"),
            Some(("2".into(), vec![b'2' as u16]))
        );
        assert_eq!(
            parse_single_press_command("press 2", "press 2"),
            Some(("2".into(), vec![b'2' as u16]))
        );
        assert_eq!(
            parse_single_press_command("press auto", "press auto"),
            Some(("Alt".into(), vec![0xA4]))
        );
        assert_eq!(
            parse_single_press_command("press caps lock", "press caps lock"),
            Some(("CapsLock".into(), vec![0x14]))
        );
        assert_eq!(
            parse_single_press_command("press f 3", "press f 3"),
            Some(("F3".into(), vec![0x72]))
        );
        assert_eq!(
            parse_single_press_command("press f one", "press f one"),
            Some(("F1".into(), vec![0x70]))
        );
        assert_eq!(
            parse_single_press_command("press question mark", "press question mark"),
            Some(("?".into(), vec![0xA0, 0xBF]))
        );
        assert_eq!(
            parse_single_press_command("press", "press ?"),
            Some(("?".into(), vec![0xA0, 0xBF]))
        );
        assert_eq!(
            parse_single_press_command("press add", "press add,"),
            Some(("@".into(), vec![0xA0, b'2' as u16]))
        );
        assert_eq!(
            parse_single_press_command("press add the red sign", "press add the red sign"),
            Some(("@".into(), vec![0xA0, b'2' as u16]))
        );
        assert_eq!(
            parse_single_press_command("press at the rate", "press at the rate"),
            Some(("@".into(), vec![0xA0, b'2' as u16]))
        );
        let keys_win = parse_builder_tokens("Windows");
        assert_eq!(keys_win, vec![("Win".into(), 0x5B)]);
        assert_eq!(format_builder_hud(&keys_win), "Win +");
        let mut built = keys_win;
        assert!(push_builder_keys(&mut built, parse_builder_tokens("shift")));
        assert_eq!(format_builder_hud(&built), "Win + Shift +");
        assert!(push_builder_keys(&mut built, parse_builder_tokens("s")));
        assert_eq!(format_builder_hud(&built), "Win + Shift + S");
        assert_eq!(
            parse_builder_tokens("w, w, w, w, w, w, w"),
            vec![("W".into(), b'W' as u16)]
        );
        assert_eq!(
            parse_builder_tokens("hashtag hashtag hashtag hashtag"),
            vec![("Shift".into(), 0xA0), ("3".into(), b'3' as u16)]
        );
        assert_eq!(
            parse_builder_tokens("pass tag"),
            vec![("Shift".into(), 0xA0), ("3".into(), b'3' as u16)]
        );
        assert_eq!(
            parse_builder_tokens("ether sign"),
            vec![("Shift".into(), 0xA0), ("2".into(), b'2' as u16)]
        );
        assert_eq!(
            parse_builder_tokens("under score"),
            vec![("Shift".into(), 0xA0), ("-".into(), 0xBD)]
        );
        assert_eq!(
            parse_builder_tokens("back slash"),
            vec![("\\".into(), 0xDC)]
        );
        assert_eq!(normalize_shortcut_phonetics("auto f 4"), "alt f4");
        assert_eq!(strip_shortcut_filler("open terminal"), "terminal");
        assert_eq!(strip_shortcut_filler("open files"), "files");
        assert_eq!(strip_shortcut_filler("open tab"), "tab");
    }

    #[test]
    fn trim_silence_drops_pure_silence_and_keeps_speech() {
        let silent = vec![0.0001f32; 16_000];
        assert!(trim_silence_16k(&silent).is_empty());

        let mut clip = vec![0.0f32; 16_000];
        for s in &mut clip[6_400..8_000] {
            *s = 0.25;
        }
        let trimmed = trim_silence_16k(&clip);
        assert!(!trimmed.is_empty());
        assert!(trimmed.len() < clip.len());
    }

    #[test]
    fn collapses_whisper_repetition_loops() {
        assert_eq!(
            collapse_repetition_loops("Exit. Exit. Exit. Exit. Exit."),
            "Exit."
        );
        assert_eq!(
            collapse_repetition_loops(
                "Okay, let's try it. Okay, let's try it. Okay, let's try it. Okay, let"
            ),
            "Okay, let's try it."
        );
        assert_eq!(
            collapse_repetition_loops("This is very very good."),
            "This is very very good."
        );
    }

    #[test]
    fn whisper_loads_and_runs_if_model_cached() {
        if let Some(path) = resolve_model_path("small-q5_1") {
            let ctx = WhisperContext::new_with_params(
                path.to_str().unwrap(),
                safe_whisper_ctx_params(),
            )
            .expect("load whisper ggml-small-q5_1.bin");
            let mut st = ctx.create_state().expect("create state");
            let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
            params.set_n_threads(4);
            params.set_language(Some("en"));
            params.set_print_special(false);
            params.set_print_progress(false);
            params.set_print_realtime(false);
            params.set_print_timestamps(false);
            let silence = vec![0.0f32; 16_000];
            st.full(params, &silence).expect("whisper full inference");
        }
    }
}
