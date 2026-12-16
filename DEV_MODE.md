# Controller Mark 2 — Dev Mode Guide

## 1. Start Dev Mode

Open PowerShell in the project root and run:

```powershell
.\scripts\with_msvc.bat npm.cmd run tauri dev
```

`scripts\with_msvc.bat` sets up the MSVC linker, Windows SDK, `xwin`, LLVM/libclang, CMake, Ninja, Vulkan SDK, and `CARGO_TARGET_DIR`.

> **Important:** Use the native **Controller Mark 2** window that Tauri opens automatically. Opening `http://localhost:1420/` in a regular browser will stay on `Loading Controller Mark 2...` because Tauri's IPC bridge (`invoke`) only runs inside the native app window.

---

## 2. How Fast Iteration Works

- **UI / React / CSS (`src/`):** Vite hot-reloads changes immediately (no Rust rebuild).
- **Rust (`src-tauri/src/`):** Tauri watches `src-tauri` and automatically runs an incremental debug rebuild + relaunches `$env:CARGO_TARGET_DIR\debug\controller-mark2.exe` (skips release LTO, so rebuilds take a few seconds).
- **Live JSON Configs:** Editing [mappings.json](mappings.json) or [voice_shortcuts.json](voice_shortcuts.json) reloads live without restarting.

---

## 3. If the Controller Isn't Detected in Dev Mode

Dev mode runs from `$env:CARGO_TARGET_DIR\debug\controller-mark2.exe` instead of `.\controller-mark2.exe`. If **HidHide** cloaking is ON and the bottom-left pill shows **No Controller**:

1. Open **HidHide & System** in the left sidebar.
2. Whitelist the current dev executable (accept the UAC prompt), or toggle HidHide cloaking **OFF** while testing.

---

## 4. Build the Standalone `.exe` When Done

Stop dev mode (`Ctrl+C`), then build the production binary and copy it to the project root:

```powershell
.\scripts\with_msvc.bat npm.cmd run tauri build
Copy-Item "$env:CARGO_TARGET_DIR\release\controller-mark2.exe" ".\controller-mark2.exe" -Force
```
