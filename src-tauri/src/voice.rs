use crate::config::{models_dir, resolve_model_path, HotkeyMode, SharedState, TranscriptEntry};
use crate::{input_sim, wheel};
use anyhow::{anyhow, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use futures_util::StreamExt;
use parking_lot::Mutex;
use serde::Serialize;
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
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

#[cfg(windows)]
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, WPARAM};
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
    ctx: WhisperContext,
}

struct WarmInput {
    dev_name: Option<String>,
    stream: cpal::Stream,
    samples: Arc<Mutex<Vec<f32>>>,
    capture_gate: Arc<AtomicBool>,
    sample_rate: u32,
}

unsafe impl Send for WarmInput {}

static MODEL_CACHE: OnceLock<Mutex<Option<CachedWhisper>>> = OnceLock::new();
static CUE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static CACHED_OUT_DEV: OnceLock<Mutex<Option<(cpal::Device, cpal::SupportedStreamConfig)>>> = OnceLock::new();
static WARM_INPUT: OnceLock<Mutex<Option<WarmInput>>> = OnceLock::new();
static REC_SESSION: OnceLock<Mutex<Option<ActiveRecording>>> = OnceLock::new();
static VOICE_TX: OnceLock<Sender<VoiceCmd>> = OnceLock::new();

fn model_cache() -> &'static Mutex<Option<CachedWhisper>> {
    MODEL_CACHE.get_or_init(|| Mutex::new(None))
}

fn cue_lock() -> &'static Mutex<()> {
    CUE_LOCK.get_or_init(|| Mutex::new(()))
}

fn cached_out_dev() -> &'static Mutex<Option<(cpal::Device, cpal::SupportedStreamConfig)>> {
    CACHED_OUT_DEV.get_or_init(|| Mutex::new(None))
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
        let (dev, def_cfg) = {
            let mut out_guard = cached_out_dev().lock();
            if out_guard.is_none() {
                let host = cpal::default_host();
                let Some(d) = host.default_output_device() else {
                    return;
                };
                let Ok(c) = d.default_output_config() else {
                    return;
                };
                *out_guard = Some((d, c));
            }
            let (d, c) = out_guard.as_ref().unwrap();
            (d.clone(), c.clone())
        };
        let sr = def_cfg.sample_rate().0;
        let channels = def_cfg.channels() as usize;
        let fmt = def_cfg.sample_format();
        let mono = render_cue(kind, sr, volume);
        if mono.is_empty() {
            return;
        }
        let dur_ms = ((mono.len() as f64 / sr as f64) * 1000.0) as u64 + 70;
        let pos = Arc::new(Mutex::new(0usize));
        let pos_cb = pos.clone();
        let cfg: StreamConfig = def_cfg.into();

        let stream = match fmt {
            SampleFormat::F32 => dev.build_output_stream(
                &cfg,
                move |data: &mut [f32], _| {
                    let mut idx = pos_cb.lock();
                    for frame in data.chunks_mut(channels) {
                        let v = mono.get(*idx).copied().unwrap_or(0.0);
                        *idx += 1;
                        for ch in frame {
                            *ch = v;
                        }
                    }
                },
                |_| {},
                None,
            ),
            SampleFormat::I16 => dev.build_output_stream(
                &cfg,
                move |data: &mut [i16], _| {
                    let mut idx = pos_cb.lock();
                    for frame in data.chunks_mut(channels) {
                        let v = (mono.get(*idx).copied().unwrap_or(0.0) * 32767.0) as i16;
                        *idx += 1;
                        for ch in frame {
                            *ch = v;
                        }
                    }
                },
                |_| {},
                None,
            ),
            _ => return,
        };

        if let Ok(stream) = stream {
            if stream.play().is_ok() {
                thread::sleep(Duration::from_millis(dur_ms));
            }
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
    #[cfg(windows)]
    {
        if let Some(gpu_idx) = detect_nvidia_vulkan_device() {
            params.use_gpu(true);
            params.gpu_device(gpu_idx);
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

    *guard = Some(CachedWhisper { path, ctx });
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

pub fn run_whisper_inference(state: &SharedState, audio_16k: &[f32]) -> Result<String> {
    ensure_model_loaded(state)?;
    let (beam_size, lang, prompt) = {
        let s = state.settings.read();
        let a = state.aliases.read();
        (s.voice_beam_size, s.voice_language.clone(), a.combined_prompt())
    };

    let guard = model_cache().lock();
    let cached = guard
        .as_ref()
        .ok_or_else(|| anyhow!("Whisper model not cached"))?;
    let mut wstate = cached
        .ctx
        .create_state()
        .map_err(|e| anyhow!("create whisper state: {e}"))?;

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
        .full(params, audio_16k)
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
    Ok(parts.join(" ").trim().to_string())
}

fn show_voice_hud(app: &AppHandle, payload: &VoiceHudPayload) {
    if let Some(win) = app.get_webview_window("voice-hud") {
        #[cfg(windows)]
        {
            if let Ok(Some(mon)) = win.primary_monitor() {
                let scale = mon.scale_factor();
                let ms = mon.size();
                let hud_w = (360.0 * scale) as i32;
                let hud_h = (76.0 * scale) as i32;
                let x = (ms.width as i32 - hud_w) / 2;
                let y = ms.height as i32 - hud_h - (72.0 * scale) as i32;
                let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
            }
        }
        let _ = win.show();
    }
    let _ = app.emit_to("voice-hud", "voice-hud-state", payload);
}

fn hide_voice_hud(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("voice-hud") {
        let _ = win.hide();
    }
}

fn ensure_warm_input(preferred_dev: &Option<String>) -> std::result::Result<(), String> {
    let mut guard = warm_input().lock();
    if let Some(w) = guard.as_ref() {
        if &w.dev_name == preferred_dev {
            return Ok(());
        }
    }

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
        stream,
        samples,
        capture_gate,
        sample_rate: sr,
    });
    Ok(())
}

fn start_recording(app: &AppHandle, state: &SharedState, source: &str) {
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

    let (samples, capture_gate, sr) = {
        let guard = warm_input().lock();
        let w = guard.as_ref().unwrap();
        w.samples.lock().clear();
        w.capture_gate.store(true, Ordering::SeqCst);
        if w.stream.play().is_err() {
            w.capture_gate.store(false, Ordering::SeqCst);
            state.voice_recording.store(false, Ordering::SeqCst);
            hide_voice_hud(app);
            play_cue(CueKind::Error, beep_en, beep_vol);
            state.log_and_emit(app, "voice", "Failed to start microphone capture.");
            return;
        }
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

fn stop_and_transcribe_impl(app: &AppHandle, state: &SharedState) {
    let active = { rec_session().lock().take() };
    state.voice_recording.store(false, Ordering::SeqCst);
    let Some(active) = active else {
        return;
    };
    active.stop_flag.store(true, Ordering::Relaxed);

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
        match run_whisper_inference(&state_w, &audio_16k) {
            Ok(raw_text) => {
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
    Press(String),
    Release,
    ToggleWheel,
    WheelNav(isize),
    WheelActivate,
    WheelBack,
    WheelClose,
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
                    VoiceCmd::Press(src) => {
                        let mode = state_worker.settings.read().voice_hotkey_mode;
                        if mode == HotkeyMode::Toggle
                            && state_worker.voice_recording.load(Ordering::SeqCst)
                        {
                            stop_and_transcribe_impl(&app, &state_worker);
                        } else {
                            start_recording(&app, &state_worker, &src);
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
        let _ = tx.send(VoiceCmd::Press(source.to_string()));
    }
}

pub fn on_trigger_release(_app: &AppHandle, _state: &SharedState) {
    if let Some(tx) = VOICE_TX.get() {
        let _ = tx.send(VoiceCmd::Release);
    }
}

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
                                let _ = app.emit(
                                    "key-captured",
                                    CapturedKeyPayload {
                                        vks: vec![mod_vk],
                                        label,
                                    },
                                );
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
                        let _ = app.emit("key-captured", CapturedKeyPayload { vks, label });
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
                                    let _ = tx.send(VoiceCmd::Press("F9".into()));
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
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), HMODULE(std::ptr::null_mut()), 0);
            if let Ok(hh) = hook {
                let _ = HOOK_HANDLE.set(hh.0 as usize);
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = UnhookWindowsHookEx(hh);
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
