use crate::config::SharedState;
use crate::input_sim::{self, MouseBtn};
use crate::{voice, wheel};
use anyhow::Result;
use quick_xml::events::Event;
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

#[cfg(windows)]
use windows::core::{s, w, PCSTR};
#[cfg(windows)]
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StickCurve {
    Precision,
    Linear,
    Quadratic,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BindingAction {
    None,
    Key { vk: u16, label: String },
    KeyChord { vks: Vec<u16>, label: String },
    MouseButton { button: String },
    ToggleWheel,
    VoiceHold,
    VoiceShortcut,
    LayerShift,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ButtonBinding {
    pub label: String,
    pub action: BindingAction,
    pub turbo: bool,
    pub turbo_interval_ms: u64,
}

fn default_mouse_on_right() -> bool {
    true
}
fn default_dpad_scroll() -> bool {
    true
}
fn default_dpad_up() -> ButtonBinding {
    ButtonBinding {
        label: "Up".into(),
        action: BindingAction::Key { vk: 0x26, label: "Up".into() },
        turbo: false,
        turbo_interval_ms: 0,
    }
}
fn default_dpad_down() -> ButtonBinding {
    ButtonBinding {
        label: "Down".into(),
        action: BindingAction::Key { vk: 0x28, label: "Down".into() },
        turbo: false,
        turbo_interval_ms: 0,
    }
}
fn default_dpad_left() -> ButtonBinding {
    ButtonBinding {
        label: "Left".into(),
        action: BindingAction::Key { vk: 0x25, label: "Left".into() },
        turbo: false,
        turbo_interval_ms: 0,
    }
}
fn default_dpad_right() -> ButtonBinding {
    ButtonBinding {
        label: "Right".into(),
        action: BindingAction::Key { vk: 0x27, label: "Right".into() },
        turbo: false,
        turbo_interval_ms: 0,
    }
}
fn default_up_label() -> String {
    "Up".into()
}
fn default_right_label() -> String {
    "Right".into()
}
fn default_down_label() -> String {
    "Down".into()
}
fn default_left_label() -> String {
    "Left".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StickArrowsConfig {
    pub dead_zone: i32,
    pub turbo_interval_ms: u64,
    pub up_vk: u16,
    pub right_vk: u16,
    pub down_vk: u16,
    pub left_vk: u16,
    #[serde(default = "default_up_label")]
    pub up_label: String,
    #[serde(default = "default_right_label")]
    pub right_label: String,
    #[serde(default = "default_down_label")]
    pub down_label: String,
    #[serde(default = "default_left_label")]
    pub left_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeftStickMouseConfig {
    pub dead_zone: i32,
    pub max_zone: i32,
    pub speed_x: f64,
    pub speed_y: f64,
    pub curve: StickCurve,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DpadScrollConfig {
    pub wheel_speed: i32,
    pub interval_ms: u64,
}

fn default_true_bool() -> bool {
    true
}

fn default_unbound() -> ButtonBinding {
    ButtonBinding {
        label: "Unbound".into(),
        action: BindingAction::None,
        turbo: false,
        turbo_interval_ms: 0,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Layer2Config {
    #[serde(default = "default_true_bool")]
    pub stick_scroll: bool,
    pub dpad_scroll: bool,
    pub dpad_up: ButtonBinding,
    pub dpad_down: ButtonBinding,
    pub dpad_left: ButtonBinding,
    pub dpad_right: ButtonBinding,
    pub stick_up_vk: u16,
    pub stick_right_vk: u16,
    pub stick_down_vk: u16,
    pub stick_left_vk: u16,
    pub stick_up_label: String,
    pub stick_right_label: String,
    pub stick_down_label: String,
    pub stick_left_label: String,
    pub rt: ButtonBinding,
    pub a: ButtonBinding,
    pub b: ButtonBinding,
    pub x: ButtonBinding,
    pub y: ButtonBinding,
    pub lb: ButtonBinding,
    pub rb: ButtonBinding,
    pub l3: ButtonBinding,
    pub r3: ButtonBinding,
    pub view: ButtonBinding,
    pub menu: ButtonBinding,
    pub guide: ButtonBinding,
}

impl Default for Layer2Config {
    fn default() -> Self {
        Self {
            stick_scroll: true,
            dpad_scroll: false,
            dpad_up: ButtonBinding {
                label: "PageUp".into(),
                action: BindingAction::Key { vk: 0x21, label: "PageUp".into() },
                turbo: false,
                turbo_interval_ms: 0,
            },
            dpad_down: ButtonBinding {
                label: "PageDown".into(),
                action: BindingAction::Key { vk: 0x22, label: "PageDown".into() },
                turbo: false,
                turbo_interval_ms: 0,
            },
            dpad_left: ButtonBinding {
                label: "Home".into(),
                action: BindingAction::Key { vk: 0x24, label: "Home".into() },
                turbo: false,
                turbo_interval_ms: 0,
            },
            dpad_right: ButtonBinding {
                label: "End".into(),
                action: BindingAction::Key { vk: 0x23, label: "End".into() },
                turbo: false,
                turbo_interval_ms: 0,
            },
            stick_up_vk: 0x21,
            stick_right_vk: 0x23,
            stick_down_vk: 0x22,
            stick_left_vk: 0x24,
            stick_up_label: "PageUp".into(),
            stick_right_label: "End".into(),
            stick_down_label: "PageDown".into(),
            stick_left_label: "Home".into(),
            rt: ButtonBinding {
                label: "Middle Click".into(),
                action: BindingAction::MouseButton { button: "middle".into() },
                turbo: false,
                turbo_interval_ms: 0,
            },
            a: ButtonBinding {
                label: "Ctrl+C".into(),
                action: BindingAction::KeyChord { vks: vec![0xA2, 0x43], label: "Ctrl+C".into() },
                turbo: false,
                turbo_interval_ms: 0,
            },
            b: ButtonBinding {
                label: "Alt+Tab".into(),
                action: BindingAction::KeyChord { vks: vec![0xA4, 0x09], label: "Alt+Tab".into() },
                turbo: false,
                turbo_interval_ms: 0,
            },
            x: ButtonBinding {
                label: "Delete".into(),
                action: BindingAction::Key { vk: 0x2E, label: "Del".into() },
                turbo: true,
                turbo_interval_ms: 120,
            },
            y: ButtonBinding {
                label: "Ctrl+V".into(),
                action: BindingAction::KeyChord { vks: vec![0xA2, 0x56], label: "Ctrl+V".into() },
                turbo: false,
                turbo_interval_ms: 0,
            },
            lb: ButtonBinding {
                label: "Voice Shortcut".into(),
                action: BindingAction::VoiceShortcut,
                turbo: false,
                turbo_interval_ms: 0,
            },
            rb: ButtonBinding {
                label: "Ctrl+Y".into(),
                action: BindingAction::KeyChord { vks: vec![0xA2, 0x59], label: "Ctrl+Y".into() },
                turbo: false,
                turbo_interval_ms: 0,
            },
            l3: default_unbound(),
            r3: default_unbound(),
            view: default_unbound(),
            menu: default_unbound(),
            guide: default_unbound(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControllerProfile {
    pub name: String,
    #[serde(default = "default_mouse_on_right")]
    pub mouse_on_right_stick: bool,
    pub left_stick: LeftStickMouseConfig,
    pub right_stick: StickArrowsConfig,
    pub dpad: DpadScrollConfig,
    #[serde(default = "default_dpad_scroll")]
    pub dpad_scroll: bool,
    #[serde(default = "default_dpad_up")]
    pub dpad_up: ButtonBinding,
    #[serde(default = "default_dpad_down")]
    pub dpad_down: ButtonBinding,
    #[serde(default = "default_dpad_left")]
    pub dpad_left: ButtonBinding,
    #[serde(default = "default_dpad_right")]
    pub dpad_right: ButtonBinding,
    pub trigger_dead_zone: i32,
    pub lt: ButtonBinding,
    pub rt: ButtonBinding,
    pub a: ButtonBinding,
    pub b: ButtonBinding,
    pub x: ButtonBinding,
    pub y: ButtonBinding,
    pub lb: ButtonBinding,
    pub rb: ButtonBinding,
    pub l3: ButtonBinding,
    pub r3: ButtonBinding,
    pub view: ButtonBinding,
    pub menu: ButtonBinding,
    pub guide: ButtonBinding,
    #[serde(default)]
    pub layer2: Layer2Config,
}

impl ControllerProfile {
    pub fn default_daily_driver() -> Self {
        Self {
            name: "EasySMX Daily Driver".to_string(),
            mouse_on_right_stick: true,
            left_stick: LeftStickMouseConfig {
                dead_zone: 4500,
                max_zone: 32000,
                speed_x: 65.0,
                speed_y: 65.0,
                curve: StickCurve::Precision,
            },
            right_stick: StickArrowsConfig {
                dead_zone: 14000,
                turbo_interval_ms: 180,
                up_vk: 0x26,
                right_vk: 0x27,
                down_vk: 0x28,
                left_vk: 0x25,
                up_label: "Up".into(),
                right_label: "Right".into(),
                down_label: "Down".into(),
                left_label: "Left".into(),
            },
            dpad: DpadScrollConfig {
                wheel_speed: 12,
                interval_ms: 28,
            },
            dpad_scroll: true,
            dpad_up: default_dpad_up(),
            dpad_down: default_dpad_down(),
            dpad_left: default_dpad_left(),
            dpad_right: default_dpad_right(),
            trigger_dead_zone: 2000,
            lt: ButtonBinding {
                label: "Right Click".into(),
                action: BindingAction::MouseButton {
                    button: "right".into(),
                },
                turbo: false,
                turbo_interval_ms: 0,
            },
            rt: ButtonBinding {
                label: "Left Click".into(),
                action: BindingAction::MouseButton {
                    button: "left".into(),
                },
                turbo: false,
                turbo_interval_ms: 0,
            },
            a: ButtonBinding {
                label: "Enter".into(),
                action: BindingAction::Key {
                    vk: 0x0D,
                    label: "Enter".into(),
                },
                turbo: false,
                turbo_interval_ms: 0,
            },
            b: ButtonBinding {
                label: "Escape".into(),
                action: BindingAction::Key {
                    vk: 0x1B,
                    label: "Esc".into(),
                },
                turbo: false,
                turbo_interval_ms: 0,
            },
            x: ButtonBinding {
                label: "Backspace".into(),
                action: BindingAction::Key {
                    vk: 0x08,
                    label: "Backspace".into(),
                },
                turbo: true,
                turbo_interval_ms: 140,
            },
            y: ButtonBinding {
                label: "Space".into(),
                action: BindingAction::Key {
                    vk: 0x20,
                    label: "Space".into(),
                },
                turbo: false,
                turbo_interval_ms: 0,
            },
            lb: ButtonBinding {
                label: "Voice Hold (STT)".into(),
                action: BindingAction::VoiceHold,
                turbo: false,
                turbo_interval_ms: 0,
            },
            rb: ButtonBinding {
                label: "Tab".into(),
                action: BindingAction::Key {
                    vk: 0x09,
                    label: "Tab".into(),
                },
                turbo: false,
                turbo_interval_ms: 0,
            },
            l3: ButtonBinding {
                label: "Shift".into(),
                action: BindingAction::Key {
                    vk: 0xA0,
                    label: "Shift".into(),
                },
                turbo: false,
                turbo_interval_ms: 0,
            },
            r3: ButtonBinding {
                label: "Ctrl".into(),
                action: BindingAction::Key {
                    vk: 0xA2,
                    label: "Ctrl".into(),
                },
                turbo: false,
                turbo_interval_ms: 0,
            },
            view: ButtonBinding {
                label: "Shortcut Wheel".into(),
                action: BindingAction::ToggleWheel,
                turbo: false,
                turbo_interval_ms: 0,
            },
            menu: ButtonBinding {
                label: "Alt + Tab".into(),
                action: BindingAction::KeyChord {
                    vks: vec![0xA4, 0x09],
                    label: "Alt+Tab".into(),
                },
                turbo: false,
                turbo_interval_ms: 0,
            },
            guide: ButtonBinding {
                label: "Middle Click".into(),
                action: BindingAction::MouseButton {
                    button: "middle".into(),
                },
                turbo: false,
                turbo_interval_ms: 0,
            },
            layer2: Layer2Config::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GamepadTelemetry {
    pub connected: bool,
    pub slot: u32,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
    pub lt: u8,
    pub rt: u8,
    pub buttons: u16,
    pub mapper_active: bool,
    pub active_layer: u8,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct RawGamepad {
    buttons: u16,
    lt: u8,
    rt: u8,
    lx: i16,
    ly: i16,
    rx: i16,
    ry: i16,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct RawXInputState {
    packet_number: u32,
    gamepad: RawGamepad,
}

type FnXInputGetState = unsafe extern "system" fn(u32, *mut RawXInputState) -> u32;

#[cfg(windows)]
fn load_xinput_fn() -> Option<FnXInputGetState> {
    unsafe {
        let module = LoadLibraryW(w!("xinput1_4.dll"))
            .or_else(|_| LoadLibraryW(w!("xinput1_3.dll")))
            .ok()?;
        // Ordinal 100 is XInputGetStateEx which exposes the Guide button (0x0400)
        if let Some(proc_ex) = GetProcAddress(module, PCSTR(100usize as *const u8)) {
            return Some(std::mem::transmute::<_, FnXInputGetState>(proc_ex));
        }
        let proc = GetProcAddress(module, s!("XInputGetState"))?;
        Some(std::mem::transmute::<_, FnXInputGetState>(proc))
    }
}

pub fn compute_mouse_delta(
    lx: i16,
    ly: i16,
    cfg: &LeftStickMouseConfig,
    dt_s: f64,
    rem_x: &mut f64,
    rem_y: &mut f64,
) -> (i32, i32) {
    let fx = lx as f64;
    let fy = ly as f64;
    let mag = fx.hypot(fy);
    let dz = cfg.dead_zone.max(0) as f64;
    let max_z = cfg.max_zone.max(cfg.dead_zone + 1000) as f64;

    if mag <= dz {
        *rem_x = 0.0;
        *rem_y = 0.0;
        return (0, 0);
    }

    let norm = ((mag - dz) / (max_z - dz)).clamp(0.0, 1.0);
    let response = match cfg.curve {
        StickCurve::Precision => 0.22 * norm + 0.78 * norm.powf(2.4),
        StickCurve::Linear => norm,
        StickCurve::Quadratic => norm * norm,
    };

    let dir_x = fx / mag;
    // XInput +Y is upward while Windows screen +Y is downward
    let dir_y = -fy / mag;

    let px_per_sec_x = cfg.speed_x * 18.0;
    let px_per_sec_y = cfg.speed_y * 18.0;

    *rem_x += dir_x * response * px_per_sec_x * dt_s;
    *rem_y += dir_y * response * px_per_sec_y * dt_s;

    let dx = rem_x.trunc() as i32;
    let dy = rem_y.trunc() as i32;
    *rem_x -= dx as f64;
    *rem_y -= dy as f64;
    (dx, dy)
}

#[derive(Default)]
struct ButtonRuntime {
    was_down: bool,
    next_turbo: Option<Instant>,
    held_vk: Option<u16>,
    held_mouse: Option<MouseBtn>,
}

impl ButtonRuntime {
    fn release_any(&mut self) {
        if let Some(vk) = self.held_vk.take() {
            input_sim::send_vk(vk, false);
        }
        if let Some(mb) = self.held_mouse.take() {
            input_sim::mouse_button(mb, false);
        }
        self.was_down = false;
        self.next_turbo = None;
    }

    fn update(
        &mut self,
        down: bool,
        binding: &ButtonBinding,
        now: Instant,
        app: &AppHandle,
        state: &SharedState,
        is_lt: bool,
        is_b: bool,
        is_x: bool,
    ) {
        let wheel_open = state.wheel_open.load(Ordering::SeqCst);

        if down && !self.was_down {
            self.was_down = true;
            self.next_turbo = Some(now + Duration::from_millis(1000));

            if (is_lt || is_x) && wheel_open {
                wheel::go_back(app, state);
                return;
            }
            if is_b && wheel_open {
                wheel::close_wheel(app, state);
                return;
            }
            if wheel_open && matches!(&binding.action, BindingAction::Key { vk: 0x0D, .. }) {
                let _ = wheel::activate_selected(app, state);
                return;
            }
            if state.shortcut_builder_active.load(Ordering::SeqCst) {
                if matches!(&binding.action, BindingAction::Key { vk: 0x0D, .. }) {
                    voice::confirm_shortcut_builder();
                    return;
                }
                if is_x || matches!(&binding.action, BindingAction::Key { vk: 0x08, .. }) {
                    voice::undo_shortcut_builder();
                    return;
                }
                if is_b || matches!(&binding.action, BindingAction::Key { vk: 0x1B, .. }) {
                    voice::cancel_shortcut_builder();
                    return;
                }
            }

            match &binding.action {
                BindingAction::None => {}
                BindingAction::Key { vk, .. } => {
                    if binding.turbo {
                        input_sim::tap_vk(*vk);
                    } else {
                        input_sim::send_vk(*vk, true);
                        self.held_vk = Some(*vk);
                    }
                }
                BindingAction::KeyChord { vks, .. } => {
                    input_sim::send_vk_chord(vks);
                }
                BindingAction::MouseButton { button } => {
                    let mb = match button.as_str() {
                        "right" => MouseBtn::Right,
                        "middle" => MouseBtn::Middle,
                        _ => MouseBtn::Left,
                    };
                    input_sim::mouse_button(mb, true);
                    self.held_mouse = Some(mb);
                }
                BindingAction::ToggleWheel => {
                    wheel::toggle_wheel(app, state);
                }
                BindingAction::VoiceHold => {
                    voice::on_trigger_press(app, state, "LB");
                }
                BindingAction::VoiceShortcut => {
                    voice::on_shortcut_press(app, state, "LB (L2)");
                }
                BindingAction::LayerShift => {}
            }
        } else if down && self.was_down {
            if !wheel_open && binding.turbo && binding.turbo_interval_ms > 0 {
                if let Some(next_at) = self.next_turbo {
                    if now >= next_at {
                        self.next_turbo = Some(now + Duration::from_millis(binding.turbo_interval_ms));
                        if let BindingAction::Key { vk, .. } = &binding.action {
                            input_sim::tap_vk(*vk);
                        }
                    }
                }
            }
        } else if !down && self.was_down {
            self.was_down = false;
            self.next_turbo = None;
            if let Some(vk) = self.held_vk.take() {
                input_sim::send_vk(vk, false);
            }
            if let Some(mb) = self.held_mouse.take() {
                input_sim::mouse_button(mb, false);
            }
            if matches!(binding.action, BindingAction::VoiceHold) {
                voice::on_trigger_release(app, state);
            } else if matches!(binding.action, BindingAction::VoiceShortcut) {
                voice::on_shortcut_release(app, state);
            }
        }
    }
}

struct MapperRuntime {
    base_layer: u8,
    effective_layer: u8,
    lt_layer_pressed_at: Option<Instant>,
    lt_layer_used_other: bool,
    rem_x: f64,
    rem_y: f64,
    last_scroll: Option<Instant>,
    rs_up: Option<Instant>,
    rs_right: Option<Instant>,
    rs_down: Option<Instant>,
    rs_left: Option<Instant>,
    dpad_up: ButtonRuntime,
    dpad_down: ButtonRuntime,
    dpad_left: ButtonRuntime,
    dpad_right: ButtonRuntime,
    lt: ButtonRuntime,
    rt: ButtonRuntime,
    a: ButtonRuntime,
    b: ButtonRuntime,
    x: ButtonRuntime,
    y: ButtonRuntime,
    lb: ButtonRuntime,
    rb: ButtonRuntime,
    l3: ButtonRuntime,
    r3: ButtonRuntime,
    view: ButtonRuntime,
    menu: ButtonRuntime,
    guide: ButtonRuntime,
}

impl Default for MapperRuntime {
    fn default() -> Self {
        Self {
            base_layer: 0,
            effective_layer: 0,
            lt_layer_pressed_at: None,
            lt_layer_used_other: false,
            rem_x: 0.0,
            rem_y: 0.0,
            last_scroll: None,
            rs_up: None,
            rs_right: None,
            rs_down: None,
            rs_left: None,
            dpad_up: ButtonRuntime::default(),
            dpad_down: ButtonRuntime::default(),
            dpad_left: ButtonRuntime::default(),
            dpad_right: ButtonRuntime::default(),
            lt: ButtonRuntime::default(),
            rt: ButtonRuntime::default(),
            a: ButtonRuntime::default(),
            b: ButtonRuntime::default(),
            x: ButtonRuntime::default(),
            y: ButtonRuntime::default(),
            lb: ButtonRuntime::default(),
            rb: ButtonRuntime::default(),
            l3: ButtonRuntime::default(),
            r3: ButtonRuntime::default(),
            view: ButtonRuntime::default(),
            menu: ButtonRuntime::default(),
            guide: ButtonRuntime::default(),
        }
    }
}

impl MapperRuntime {
    fn release_layer_inputs(&mut self) {
        self.last_scroll = None;
        self.rs_up = None;
        self.rs_right = None;
        self.rs_down = None;
        self.rs_left = None;
        self.dpad_up.release_any();
        self.dpad_down.release_any();
        self.dpad_left.release_any();
        self.dpad_right.release_any();
        self.rt.release_any();
        self.a.release_any();
        self.b.release_any();
        self.x.release_any();
        self.y.release_any();
        self.lb.release_any();
        self.rb.release_any();
        self.l3.release_any();
        self.r3.release_any();
        self.view.release_any();
        self.menu.release_any();
        self.guide.release_any();
    }

    fn release_all(&mut self) {
        self.base_layer = 0;
        self.effective_layer = 0;
        self.lt_layer_pressed_at = None;
        self.lt_layer_used_other = false;
        self.rem_x = 0.0;
        self.rem_y = 0.0;
        self.lt.release_any();
        self.release_layer_inputs();
    }
}

fn handle_turbo_dir(active: bool, timer: &mut Option<Instant>, vk: u16, interval_ms: u64, now: Instant) {
    if !active {
        *timer = None;
        return;
    }
    match *timer {
        None => {
            *timer = Some(now);
            input_sim::tap_vk(vk);
        }
        Some(prev) => {
            if now.duration_since(prev) >= Duration::from_millis(interval_ms.max(40)) {
                *timer = Some(now);
                input_sim::tap_vk(vk);
            }
        }
    }
}

fn handle_wheel_dir(
    active: bool,
    timer: &mut Option<Instant>,
    delta: isize,
    interval_ms: u64,
    now: Instant,
    app: &AppHandle,
    state: &SharedState,
) {
    if !active {
        *timer = None;
        return;
    }
    match *timer {
        None => {
            *timer = Some(now);
            wheel::step_selection(app, state, delta);
        }
        Some(prev) => {
            if now.duration_since(prev) >= Duration::from_millis(interval_ms.max(150)) {
                *timer = Some(now);
                wheel::step_selection(app, state, delta);
            }
        }
    }
}

pub fn spawn_gamepad_loop(app: AppHandle, state: SharedState) {
    thread::Builder::new()
        .name("xinput-250hz".into())
        .spawn(move || {
            #[cfg(windows)]
            let xinput_fn = load_xinput_fn();
            #[cfg(not(windows))]
            let xinput_fn: Option<FnXInputGetState> = None;

            let Some(get_state) = xinput_fn else {
                state.log_and_emit(&app, "gamepad", "Failed to load xinput1_4.dll / xinput1_3.dll");
                return;
            };

            let mut rt = MapperRuntime::default();
            let mut active_slot: Option<u32> = None;
            let mut last_tick = Instant::now();
            let mut last_telemetry = Instant::now();
            let mut last_cfg_check = Instant::now();
            let mut last_mappings_mtime = crate::config::external_mappings_path()
                .and_then(|p| std::fs::metadata(p).ok()?.modified().ok());

            loop {
                let tick_start = Instant::now();
                let dt_s = tick_start.duration_since(last_tick).as_secs_f64().clamp(0.001, 0.05);
                last_tick = tick_start;

                if tick_start.duration_since(last_cfg_check) >= Duration::from_millis(500) {
                    last_cfg_check = tick_start;
                    if let Some(mpath) = crate::config::external_mappings_path() {
                        if let Ok(mtime) = std::fs::metadata(&mpath).and_then(|m| m.modified()) {
                            if last_mappings_mtime != Some(mtime) {
                                last_mappings_mtime = Some(mtime);
                                if let Ok(raw_json) = std::fs::read_to_string(&mpath) {
                                    if let Ok(parsed) = serde_json::from_str::<ControllerProfile>(&raw_json) {
                                        *state.profile.write() = parsed.clone();
                                        let _ = std::fs::write(
                                            crate::config::config_dir().join("profile.json"),
                                            serde_json::to_string_pretty(&parsed).unwrap_or(raw_json),
                                        );
                                        let _ = app.emit("profile-reloaded", &parsed);
                                        state.log_and_emit(&app, "system", "Reloaded controller mappings from mappings.json.");
                                    }
                                }
                            }
                        }
                    }
                }

                let mut raw = RawXInputState::default();
                let mut found_slot: Option<u32> = None;

                let candidates: [u32; 4] = if let Some(s) = active_slot {
                    [s, (s + 1) % 4, (s + 2) % 4, (s + 3) % 4]
                } else {
                    [0, 1, 2, 3]
                };

                for slot in candidates {
                    let res = unsafe { get_state(slot, &mut raw) };
                    if res == 0 {
                        found_slot = Some(slot);
                        break;
                    }
                }

                let connected = found_slot.is_some();
                let prev_connected = state.controller_connected.swap(connected, Ordering::SeqCst);
                if connected && !prev_connected {
                    active_slot = found_slot;
                    state.log_and_emit(
                        &app,
                        "gamepad",
                        format!("Controller connected on XInput slot {}", found_slot.unwrap_or(0)),
                    );
                } else if !connected && prev_connected {
                    active_slot = None;
                    rt.release_all();
                    state.log_and_emit(&app, "gamepad", "Controller disconnected.");
                }

                let mapper_active = state.mapper_active.load(Ordering::SeqCst);

                if connected && mapper_active {
                    let profile = state.profile.read().clone();
                    let g = raw.gamepad;

                    let (mouse_x, mouse_y, arrow_x, arrow_y) = if profile.mouse_on_right_stick {
                        (g.rx, g.ry, g.lx, g.ly)
                    } else {
                        (g.lx, g.ly, g.rx, g.ry)
                    };

                    let wheel_open = state.wheel_open.load(Ordering::Relaxed);

                    // 0. Triggers & Layer Shift (LT Tap = Toggle Layer 1/2, LT Hold = Quick Dip into other layer)
                    let trig_thresh = ((profile.trigger_dead_zone.max(0) * 255) / 32767).clamp(15, 250) as u8;
                    let trig_rel = trig_thresh.saturating_sub(12).max(5);
                    let lt_down = if rt.lt.was_down { g.lt >= trig_rel } else { g.lt >= trig_thresh };
                    let rt_down = if rt.rt.was_down { g.rt >= trig_rel } else { g.rt >= trig_thresh };

                    if matches!(profile.lt.action, BindingAction::LayerShift) {
                        if lt_down && !rt.lt.was_down {
                            rt.lt.was_down = true;
                            if wheel_open {
                                wheel::go_back(&app, &state);
                                rt.lt_layer_pressed_at = None;
                            } else {
                                rt.lt_layer_pressed_at = Some(tick_start);
                                rt.lt_layer_used_other = false;
                                rt.release_layer_inputs();
                                rt.effective_layer = rt.base_layer ^ 1;
                            }
                        } else if lt_down && rt.lt.was_down {
                            if let Some(pressed_at) = rt.lt_layer_pressed_at {
                                let dpad_any = (g.buttons & 0x000F) != 0;
                                let btn_any = (g.buttons & 0xF3F0) != 0;
                                let stick_any = (arrow_x as i32).abs() > profile.right_stick.dead_zone
                                    || (arrow_y as i32).abs() > profile.right_stick.dead_zone;
                                if rt_down || dpad_any || btn_any || stick_any {
                                    rt.lt_layer_used_other = true;
                                }
                                if tick_start.duration_since(pressed_at) >= Duration::from_millis(280) {
                                    rt.lt_layer_used_other = true;
                                }
                            }
                        } else if !lt_down && rt.lt.was_down {
                            rt.lt.was_down = false;
                            if let Some(pressed_at) = rt.lt_layer_pressed_at.take() {
                                let is_tap = !rt.lt_layer_used_other
                                    && tick_start.duration_since(pressed_at) < Duration::from_millis(280);
                                rt.release_layer_inputs();
                                if is_tap {
                                    rt.base_layer ^= 1;
                                    voice::show_layer_toast(&app, &state, rt.base_layer + 1);
                                }
                                rt.effective_layer = rt.base_layer;
                            }
                        }
                    } else {
                        rt.lt.update(lt_down, &profile.lt, tick_start, &app, &state, true, false, false);
                    }

                    let use_l2 = rt.effective_layer == 1;

                    // 1. Mouse Stick -> Mouse Cursor (disabled while Shortcut Wheel is open)
                    if !wheel_open {
                        let (dx, dy) = compute_mouse_delta(
                            mouse_x,
                            mouse_y,
                            &profile.left_stick,
                            dt_s,
                            &mut rt.rem_x,
                            &mut rt.rem_y,
                        );
                        if dx != 0 || dy != 0 {
                            input_sim::move_mouse_relative(dx, dy);
                        }
                    } else {
                        rt.rem_x = 0.0;
                        rt.rem_y = 0.0;
                    }

                    // 2. Arrow Stick -> Navigate Wheel when open, Mouse Scroll on Layer 2 if enabled, or Directional Keys
                    let r_dz = profile.right_stick.dead_zone;
                    let r_turbo = profile.right_stick.turbo_interval_ms;
                    let (s_up, s_right, s_down, s_left) = if use_l2 {
                        (
                            profile.layer2.stick_up_vk,
                            profile.layer2.stick_right_vk,
                            profile.layer2.stick_down_vk,
                            profile.layer2.stick_left_vk,
                        )
                    } else {
                        (
                            profile.right_stick.up_vk,
                            profile.right_stick.right_vk,
                            profile.right_stick.down_vk,
                            profile.right_stick.left_vk,
                        )
                    };
                    if wheel_open {
                        handle_wheel_dir(arrow_y as i32 > r_dz, &mut rt.rs_up, -1, r_turbo, tick_start, &app, &state);
                        handle_wheel_dir((arrow_x as i32) > r_dz, &mut rt.rs_right, 1, r_turbo, tick_start, &app, &state);
                        handle_wheel_dir((arrow_y as i32) < -r_dz, &mut rt.rs_down, 1, r_turbo, tick_start, &app, &state);
                        handle_wheel_dir((arrow_x as i32) < -r_dz, &mut rt.rs_left, -1, r_turbo, tick_start, &app, &state);
                    } else if use_l2 && profile.layer2.stick_scroll {
                        rt.rs_up = None;
                        rt.rs_right = None;
                        rt.rs_down = None;
                        rt.rs_left = None;
                        let ax = arrow_x as i32;
                        let ay = arrow_y as i32;
                        if ax.abs() > r_dz || ay.abs() > r_dz {
                            let should_scroll = match rt.last_scroll {
                                None => true,
                                Some(prev) => {
                                    tick_start.duration_since(prev)
                                        >= Duration::from_millis(profile.dpad.interval_ms.max(16))
                                }
                            };
                            if should_scroll {
                                rt.last_scroll = Some(tick_start);
                                let step = profile.dpad.wheel_speed * 10;
                                let v = if ay > r_dz { step } else if ay < -r_dz { -step } else { 0 };
                                let h = if ax > r_dz { step } else if ax < -r_dz { -step } else { 0 };
                                input_sim::mouse_scroll(v, h);
                            }
                        } else if !profile.layer2.dpad_scroll {
                            rt.last_scroll = None;
                        }
                    } else {
                        handle_turbo_dir(arrow_y as i32 > r_dz, &mut rt.rs_up, s_up, r_turbo, tick_start);
                        handle_turbo_dir((arrow_x as i32) > r_dz, &mut rt.rs_right, s_right, r_turbo, tick_start);
                        handle_turbo_dir((arrow_y as i32) < -r_dz, &mut rt.rs_down, s_down, r_turbo, tick_start);
                        handle_turbo_dir((arrow_x as i32) < -r_dz, &mut rt.rs_left, s_left, r_turbo, tick_start);
                    }

                    // 3. D-Pad -> Mouse Scroll Wheel or Custom Button Mappings (per active layer)
                    let d_up = (g.buttons & 0x0001) != 0;
                    let d_down = (g.buttons & 0x0002) != 0;
                    let d_left = (g.buttons & 0x0004) != 0;
                    let d_right = (g.buttons & 0x0008) != 0;
                    let dpad_scroll = if use_l2 { profile.layer2.dpad_scroll } else { profile.dpad_scroll };
                    if dpad_scroll {
                        rt.dpad_up.release_any();
                        rt.dpad_down.release_any();
                        rt.dpad_left.release_any();
                        rt.dpad_right.release_any();
                        if d_up || d_down || d_left || d_right {
                            let should_scroll = match rt.last_scroll {
                                None => true,
                                Some(prev) => {
                                    tick_start.duration_since(prev)
                                        >= Duration::from_millis(profile.dpad.interval_ms.max(16))
                                }
                            };
                            if should_scroll {
                                rt.last_scroll = Some(tick_start);
                                let step = profile.dpad.wheel_speed * 10;
                                let v = if d_up { step } else if d_down { -step } else { 0 };
                                let h = if d_right { step } else if d_left { -step } else { 0 };
                                input_sim::mouse_scroll(v, h);
                            }
                        } else {
                            rt.last_scroll = None;
                        }
                    } else {
                        rt.last_scroll = None;
                        let (du, dd, dl, dr) = if use_l2 {
                            (&profile.layer2.dpad_up, &profile.layer2.dpad_down, &profile.layer2.dpad_left, &profile.layer2.dpad_right)
                        } else {
                            (&profile.dpad_up, &profile.dpad_down, &profile.dpad_left, &profile.dpad_right)
                        };
                        rt.dpad_up.update(d_up, du, tick_start, &app, &state, false, false, false);
                        rt.dpad_down.update(d_down, dd, tick_start, &app, &state, false, false, false);
                        rt.dpad_left.update(d_left, dl, tick_start, &app, &state, false, false, false);
                        rt.dpad_right.update(d_right, dr, tick_start, &app, &state, false, false, false);
                    }

                    // 4. Right Trigger & Face, Shoulder, Thumb, Center Buttons (per active layer)
                    let (b_rt, b_a, b_b, b_x, b_y, b_lb, b_rb, b_l3, b_r3, b_view, b_menu, b_guide) = if use_l2 {
                        (
                            &profile.layer2.rt,
                            &profile.layer2.a,
                            &profile.layer2.b,
                            &profile.layer2.x,
                            &profile.layer2.y,
                            &profile.layer2.lb,
                            &profile.layer2.rb,
                            &profile.layer2.l3,
                            &profile.layer2.r3,
                            &profile.layer2.view,
                            &profile.layer2.menu,
                            &profile.layer2.guide,
                        )
                    } else {
                        (
                            &profile.rt,
                            &profile.a,
                            &profile.b,
                            &profile.x,
                            &profile.y,
                            &profile.lb,
                            &profile.rb,
                            &profile.l3,
                            &profile.r3,
                            &profile.view,
                            &profile.menu,
                            &profile.guide,
                        )
                    };
                    rt.rt.update(rt_down, b_rt, tick_start, &app, &state, false, false, false);

                    let btn = g.buttons;
                    rt.a.update((btn & 0x1000) != 0, b_a, tick_start, &app, &state, false, false, false);
                    rt.b.update((btn & 0x2000) != 0, b_b, tick_start, &app, &state, false, true, false);
                    rt.x.update((btn & 0x4000) != 0, b_x, tick_start, &app, &state, false, false, true);
                    rt.y.update((btn & 0x8000) != 0, b_y, tick_start, &app, &state, false, false, false);
                    rt.lb.update((btn & 0x0100) != 0, b_lb, tick_start, &app, &state, false, false, false);
                    rt.rb.update((btn & 0x0200) != 0, b_rb, tick_start, &app, &state, false, false, false);
                    rt.l3.update((btn & 0x0040) != 0, b_l3, tick_start, &app, &state, false, false, false);
                    rt.r3.update((btn & 0x0080) != 0, b_r3, tick_start, &app, &state, false, false, false);
                    rt.view.update((btn & 0x0020) != 0, b_view, tick_start, &app, &state, false, false, false);
                    rt.menu.update((btn & 0x0010) != 0, b_menu, tick_start, &app, &state, false, false, false);
                    rt.guide.update((btn & 0x0400) != 0, b_guide, tick_start, &app, &state, false, false, false);
                } else {
                    rt.release_all();
                }

                // Emit ~30 Hz telemetry to UI even when mapper is paused
                if tick_start.duration_since(last_telemetry) >= Duration::from_millis(33) {
                    last_telemetry = tick_start;
                    let g = raw.gamepad;
                    let tel = GamepadTelemetry {
                        connected,
                        slot: found_slot.unwrap_or(0),
                        lx: g.lx,
                        ly: g.ly,
                        rx: g.rx,
                        ry: g.ry,
                        lt: g.lt,
                        rt: g.rt,
                        buttons: g.buttons,
                        mapper_active,
                        active_layer: rt.effective_layer + 1,
                    };
                    let _ = app.emit_to("main", "gamepad-telemetry", &tel);
                }

                thread::sleep(Duration::from_millis(if connected { 4 } else { 150 }));
            }
        })
        .expect("spawn gamepad thread");
}

fn qt_code_to_vk(code: u32) -> Option<(u16, String)> {
    let pair = match code {
        0x01000000 => (0x1B, "Esc".into()),
        0x01000001 => (0x09, "Tab".into()),
        0x01000003 => (0x08, "Backspace".into()),
        0x01000004 => (0x0D, "Enter".into()),
        0x01000012 => (0x25, "Left".into()),
        0x01000013 => (0x26, "Up".into()),
        0x01000014 => (0x27, "Right".into()),
        0x01000015 => (0x28, "Down".into()),
        0x01000020 => (0xA0, "Shift".into()),
        0x01000021 => (0xA2, "Ctrl".into()),
        0x01000023 => (0xA4, "Alt".into()),
        0x01000030..=0x01000047 => {
            let n = (code - 0x01000030) as u16;
            (0x70 + n, format!("F{}", n + 1))
        }
        0x20 => (0x20, "Space".into()),
        0x30..=0x39 => (code as u16, ((code as u8) as char).to_string()),
        0x41..=0x5A => (code as u16, ((code as u8) as char).to_string()),
        _ => return None,
    };
    Some(pair)
}

pub fn import_amgp_xml(xml: &str) -> Result<ControllerProfile> {
    let mut profile = ControllerProfile::default_daily_driver();
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut path: Vec<String> = Vec::new();
    let mut stick_idx: Option<u32> = None;
    let mut trigger_idx: Option<u32> = None;
    let mut btn_idx: Option<u32> = None;
    let mut cur_turbo = false;
    let mut cur_turbo_ms = 140u64;
    let mut cur_slots: Vec<(String, String)> = Vec::new();
    let mut cur_code = String::new();
    let mut cur_mode = String::new();
    let mut cur_exec_args = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                let mut index_attr: Option<u32> = None;
                for attr in e.attributes().flatten() {
                    if attr.key.as_ref() == b"index" {
                        index_attr = std::str::from_utf8(&attr.value).ok().and_then(|s| s.parse().ok());
                    }
                }
                match tag.as_str() {
                    "stick" => stick_idx = index_attr,
                    "trigger" => trigger_idx = index_attr,
                    "button" => {
                        btn_idx = index_attr;
                        cur_turbo = false;
                        cur_turbo_ms = 140;
                        cur_slots.clear();
                    }
                    "slot" => {
                        cur_code.clear();
                        cur_mode.clear();
                        cur_exec_args.clear();
                    }
                    _ => {}
                }
                path.push(tag);
            }
            Ok(Event::Text(t)) => {
                let txt = t.unescape().unwrap_or_default().to_string();
                let cur = path.last().map(|s| s.as_str()).unwrap_or("");
                match cur {
                    "profilename" => profile.name = txt,
                    "deadZone" => {
                        if let Ok(v) = txt.parse::<i32>() {
                            if path.iter().any(|p| p == "stick") {
                                if stick_idx == Some(1) {
                                    profile.left_stick.dead_zone = v;
                                } else if stick_idx == Some(2) {
                                    profile.right_stick.dead_zone = v;
                                }
                            } else if path.iter().any(|p| p == "trigger") {
                                profile.trigger_dead_zone = v;
                            }
                        }
                    }
                    "maxZone" => {
                        if stick_idx == Some(1) {
                            if let Ok(v) = txt.parse::<i32>() {
                                profile.left_stick.max_zone = v;
                            }
                        }
                    }
                    "mousespeedx" => {
                        if stick_idx == Some(1) {
                            if let Ok(v) = txt.parse::<f64>() {
                                profile.left_stick.speed_x = v;
                            }
                        }
                    }
                    "mousespeedy" => {
                        if stick_idx == Some(1) {
                            if let Ok(v) = txt.parse::<f64>() {
                                profile.left_stick.speed_y = v;
                            }
                        }
                    }
                    "wheelspeedy" => {
                        if let Ok(v) = txt.parse::<i32>() {
                            profile.dpad.wheel_speed = v;
                        }
                    }
                    "useturbo" => cur_turbo = txt == "true",
                    "turbointerval" => {
                        if let Ok(v) = txt.parse::<u64>() {
                            cur_turbo_ms = v;
                            if stick_idx == Some(2) {
                                profile.right_stick.turbo_interval_ms = v;
                            }
                        }
                    }
                    "code" => cur_code = txt,
                    "mode" => cur_mode = txt,
                    "arguments" => cur_exec_args = txt,
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if tag == "slot" && !cur_mode.is_empty() {
                    let val = if cur_mode == "execute" {
                        cur_exec_args.clone()
                    } else {
                        cur_code.clone()
                    };
                    cur_slots.push((cur_mode.clone(), val));
                } else if tag == "button" {
                    if let Some(bi) = btn_idx.take() {
                        let binding = slots_to_binding(&cur_slots, cur_turbo, cur_turbo_ms);
                        match bi {
                            1 => profile.a = binding,
                            2 => profile.b = binding,
                            3 => profile.x = binding,
                            4 => profile.y = binding,
                            5 => profile.view = binding,
                            6 => profile.guide = binding,
                            7 => profile.menu = binding,
                            8 => profile.l3 = binding,
                            9 => profile.r3 = binding,
                            10 => {
                                // Preserve VoiceHold if bound to F9 (0x01000038)
                                if cur_slots.iter().any(|(m, c)| m == "keyboard" && c == "0x01000038") {
                                    profile.lb = ControllerProfile::default_daily_driver().lb;
                                } else {
                                    profile.lb = binding;
                                }
                            }
                            11 => profile.rb = binding,
                            _ => {}
                        }
                    }
                } else if tag == "stick" {
                    stick_idx = None;
                } else if tag == "trigger" {
                    trigger_idx = None;
                }
                path.pop();
            }
            Ok(Event::Eof) => break,
            Err(err) => return Err(anyhow::anyhow!("XML parse error: {err}")),
            _ => {}
        }
    }
    let _ = trigger_idx;
    Ok(profile)
}

fn slots_to_binding(slots: &[(String, String)], turbo: bool, turbo_ms: u64) -> ButtonBinding {
    if slots.is_empty() {
        return ButtonBinding {
            label: "Unbound".into(),
            action: BindingAction::None,
            turbo: false,
            turbo_interval_ms: 0,
        };
    }
    if slots.iter().any(|(m, args)| m == "execute" && args.contains("Control+Alt+Space")) {
        return ButtonBinding {
            label: "Shortcut Wheel".into(),
            action: BindingAction::ToggleWheel,
            turbo: false,
            turbo_interval_ms: 0,
        };
    }
    if slots.len() == 1 && slots[0].0 == "mousebutton" {
        let btn = match slots[0].1.as_str() {
            "2" => ("middle", "Middle Click"),
            "3" => ("right", "Right Click"),
            _ => ("left", "Left Click"),
        };
        return ButtonBinding {
            label: btn.1.into(),
            action: BindingAction::MouseButton {
                button: btn.0.into(),
            },
            turbo: false,
            turbo_interval_ms: 0,
        };
    }
    let mut vks = Vec::new();
    let mut labels = Vec::new();
    for (mode, code_str) in slots {
        if mode == "keyboard" {
            let parsed = if let Some(hex) = code_str.strip_prefix("0x") {
                u32::from_str_radix(hex, 16).ok()
            } else {
                code_str.parse::<u32>().ok()
            };
            if let Some(c) = parsed.and_then(qt_code_to_vk) {
                vks.push(c.0);
                labels.push(c.1);
            }
        }
    }
    if vks.len() == 1 {
        let lbl = labels.into_iter().next().unwrap_or_default();
        ButtonBinding {
            label: lbl.clone(),
            action: BindingAction::Key {
                vk: vks[0],
                label: lbl,
            },
            turbo,
            turbo_interval_ms: if turbo { turbo_ms } else { 0 },
        }
    } else if vks.len() > 1 {
        let lbl = labels.join("+");
        ButtonBinding {
            label: lbl.clone(),
            action: BindingAction::KeyChord { vks, label: lbl },
            turbo: false,
            turbo_interval_ms: 0,
        }
    } else {
        ButtonBinding {
            label: "Unbound".into(),
            action: BindingAction::None,
            turbo: false,
            turbo_interval_ms: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DEFAULT_AMGP_XML;

    #[test]
    fn imports_easysmx_amgp_xml() {
        let p = import_amgp_xml(DEFAULT_AMGP_XML).expect("import amgp");
        assert_eq!(p.name, "EasySMX Daily Driver");
        assert_eq!(p.left_stick.dead_zone, 4500);
        assert_eq!(p.left_stick.speed_x, 65.0);
        assert_eq!(p.right_stick.dead_zone, 14000);
        assert_eq!(p.right_stick.turbo_interval_ms, 180);
        assert_eq!(p.trigger_dead_zone, 2000);
        assert!(p.x.turbo);
        assert_eq!(p.x.turbo_interval_ms, 140);
        assert!(matches!(p.view.action, BindingAction::ToggleWheel));
        assert!(matches!(p.lb.action, BindingAction::VoiceHold));
    }

    #[test]
    fn precision_curve_respects_deadzone_and_accumulates_subpixels() {
        let cfg = ControllerProfile::default_daily_driver().left_stick;
        let mut rx = 0.0;
        let mut ry = 0.0;
        assert_eq!(compute_mouse_delta(2000, -2000, &cfg, 0.004, &mut rx, &mut ry), (0, 0));

        // Slightly outside deadzone: accumulates subpixel remainders across ticks
        let mut total_x = 0;
        for _ in 0..20 {
            let (dx, dy) = compute_mouse_delta(6500, 0, &cfg, 0.004, &mut rx, &mut ry);
            total_x += dx;
            assert_eq!(dy, 0);
        }
        assert!(total_x > 0);

        // Full right + up deflection -> positive X, negative Y (screen coords)
        rx = 0.0;
        ry = 0.0;
        let (dx, dy) = compute_mouse_delta(32000, 32000, &cfg, 0.004, &mut rx, &mut ry);
        assert!(dx > 0);
        assert!(dy < 0);
    }
}
