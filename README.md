# Controller Mark 2 (`D:\controller mark2`)

**Controller Mark 2** is a unified, single-binary Rust + Tauri v2 Windows desktop application (`controller-mark2.exe`) that consolidates all four components from `D:\controller` into one seamless native process with a **macOS Sequoia Dark Mode** interface.

---

## What Was Combined Into One Binary

| Legacy Component (`D:\controller`) | Mark 2 Rust Module | What Changed |
| --- | --- | --- |
| **AntiMicroX (`antimicrox.exe` + `.amgp` + VBS wrapper)** | `src-tauri/src/gamepad.rs`, `input_sim.rs` | Native **250 Hz XInput** loop (`xinput1_4.dll` ordinal `#100` `XInputGetStateEx`, enabling the **Guide** center button) + Win32 `SendInput`, preloaded with `EasySMX Daily Driver` and `.amgp` XML import. No `SDL_JOYSTICK_*` env hacks needed. |
| **Kando (`Kando.exe` + `menus.json`)** | `src-tauri/src/wheel.rs`, `src/windows/WheelOverlay.tsx` | Frameless, transparent, non-focus-stealing (`WS_EX_NOACTIVATE`) radial shortcut overlay inside the same executable, preloaded with your entire `Daily Wheel` (including nested ergonomic letter keyboards), instant `View` / `Ctrl+Alt+Space` toggle, and `LT` / Right-Click back navigation. |
| **HidHide (`configure_hidhide.ps1`) + Setup Scripts** | `src-tauri/src/hidhide.rs`, `system.rs` | Native Win32 `SetupDiGetClassDevsW` HID controller discovery, `HidHideCLI.exe` integration with built-in `--elevated-op` UAC helper, `ms-gamebar` popup suppression, and elevated Windows Startup task management. |
| **Sandex Voice (`voice.py` + `.venv` + `alias.json`)** | `src-tauri/src/voice.rs`, `aliases.rs`, `VoiceHud.tsx` | Zero-Python WASAPI microphone capture (`cpal`), multi-tone sine-wave cues, statically linked `whisper-rs` (`whisper.cpp`), direct `LB` + global `F9` (`WH_KEYBOARD_LL`) Hold-to-Speak, `fancy-regex` alias engine (`alias.json`), Win32 Clipboard/Unicode insertion, and floating Voice HUD pill. |

---

## Default Controller Mappings (`EasySMX Daily Driver`)

| Input | Action | Notes |
| --- | --- | --- |
| **Left Stick** | Mouse cursor | `precision` curve, speed `65`, `deadZone` `4500`, `maxZone` `32000` |
| **Right Stick** | Arrow keys (`Up/Right/Down/Left`) | `deadZone` `14000`, Turbo `180 ms` |
| **D-Pad** | Mouse scroll wheel | 8-way vertical & horizontal (`wheelspeed` `12`) |
| **RT / LT** | Left Click / Right Click | `deadZone` `2000`; inside Shortcut Wheel, `LT` goes back one level |
| **A / B / X / Y** | `Enter` / `Escape` / `Backspace` / `Space` | `X` has Turbo `140 ms`; `B` closes Shortcut Wheel |
| **LB / RB** | **Voice Hold (STT)** / `Tab` | Hold `LB` (or `F9`) to speak, release to transcribe & paste |
| **L3 / R3** *(M1 / M2 paddles)* | `Shift` / `Ctrl` | Hold for capitals & shortcuts |
| **View (Back)** | Toggle **Daily Wheel** | Also triggered by `Ctrl+Alt+Space`; works over RDP |
| **Menu (Start)** | `Alt + Tab` | Window switcher |
| **Guide** *(center button)* | Middle Click | Supported directly via `XInputGetStateEx` |

---

## Safe Side-by-Side Testing & Switching from Legacy v1

When you launch `controller-mark2.exe`:
- If `antimicrox.exe` or `voice.py` is already running, Mark 2 **automatically pauses its own mapper and `F9` hook** so you never get double inputs. You can inspect the live EasySMX visualizer, test the Whisper alias sandbox, and edit profiles safely.
- Click **"Activate Mark 2"** in the top Overview banner to cleanly stop Legacy v1 processes, whitelist `controller-mark2.exe` in HidHide, and enable live mapping + `F9` voice dictation.
- Click **"Switch Back to Legacy v1"** anytime to pause Mark 2 and re-launch AntiMicroX, Kando, and Voice v1.

---

## Config & Model Locations

- **Settings, Profile, Wheel & Aliases:** `%APPDATA%\ControllerMark2\` (`settings.json`, `profile.json`, `menus.json`, `alias.json`)
- **Whisper GGML Models:** `%LOCALAPPDATA%\ControllerMark2\models\` (pre-cached with `ggml-small-q5_1.bin`)

---

## UI Choice: Tauri v2 vs. Pure-Rust UI Alternatives

**Why Tauri v2 was chosen here:**
- Windows 11 includes **Edge WebView2** out-of-the-box, keeping `controller-mark2.exe` a compact single executable while giving full hardware-accelerated CSS translucency (`backdrop-filter: blur`), SVG gamepad telemetry, crisp macOS Sequoia Dark Mode typography, and frameless transparent overlay windows (`wheel` and `voice-hud`).
- 100% of performance-critical logic (250 Hz XInput polling, `SendInput`, `WH_KEYBOARD_LL` hook, WASAPI audio capture, `whisper.cpp` inference, and `fancy-regex` alias expansion) still executes in **pure compiled Rust**.

If you ever want to eliminate WebView2 and go **100% pure Rust for the UI too**, here are the top three alternatives with concrete examples:

### 1. `egui` (`eframe`) — Immediate-Mode Pure Rust GUI
Best for ultra-low-latency dashboards, embedded overlays, and zero external runtime dependencies.
```rust
use eframe::egui;

struct Mark2App { mapper_active: bool }

impl eframe::App for Mark2App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Controller Mark 2");
            ui.checkbox(&mut self.mapper_active, "250 Hz XInput Mapper");
        });
    }
}
```
*Trade-off:* Very fast and compiles to one standalone `.exe` with no WebView2, though achieving macOS frosted blur + CSS-grade radial wheel animations takes custom `egui::Painter` vector drawing.

### 2. `iced` — Elm-Architecture Retained-Mode Pure Rust GUI
Best for structured desktop settings apps with clean state/message separation and `wgpu` rendering (used by System76's COSMIC desktop).
```rust
use iced::widget::{button, column, text};

#[derive(Default)]
struct State { active: bool }

#[derive(Debug, Clone)]
enum Message { Toggle }

fn update(state: &mut State, msg: Message) {
    match msg { Message::Toggle => state.active = !state.active }
}

fn view(state: &State) -> iced::Element<'_, Message> {
    column![
        text(if state.active { "Mapper Active" } else { "Mapper Paused" }),
        button("Toggle Mapper").on_press(Message::Toggle),
    ].into()
}
```
*Trade-off:* Clean native `wgpu` rendering and great macOS-like theming support, though multi-window click-through transparent overlays (`voice-hud` + `wheel`) require careful `iced::multi_window` + Win32 `HWND` window-style setup.

### 3. `gpui` (Zed's GPU-Accelerated Rust UI Framework)
Best for ultra-fluid 120 Hz custom dark desktop UIs with Tailwind-like Rust styling builders.
```rust
// Conceptual GPUI view builder
div()
    .bg(rgb(0x141417))
    .text_color(rgb(0xf5f5f7))
    .rounded_lg()
    .child("Controller Mark 2")
```
*Trade-off:* Incredible GPU speed and modern dark aesthetics, but steeper API churn and heavier build footprint than `egui`/`iced` or Tauri v2 on Windows.
