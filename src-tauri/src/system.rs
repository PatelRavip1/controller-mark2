use crate::config::LegacyStatus;
use crate::hidhide;
use anyhow::{anyhow, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, HANDLE};
#[cfg(windows)]
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
#[cfg(windows)]
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
#[cfg(windows)]
use windows::Win32::System::Registry::{
    RegCreateKeyExW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE,
    REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
};
#[cfg(windows)]
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcess, OpenProcessToken, TerminateProcess,
    WaitForSingleObject, INFINITE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
#[cfg(windows)]
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

pub const STARTUP_TASK_NAME: &str = "Controller Mark 2 Elevated";
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ElevatedOp {
    HidHideSetup { exe_path: String },
    HidHideDevice { instance_id: String, hide: bool },
    HidHideCloak { enable: bool },
    RegisterStartupTask { exe_path: String },
    UnregisterStartupTask,
    StopLegacyAndSetupHidHide { exe_path: String },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemStatus {
    pub is_elevated: bool,
    pub legacy: LegacyStatus,
    pub ms_gamebar_silenced: bool,
    pub startup_task_registered: bool,
    pub exe_path: String,
    pub config_dir: String,
    pub models_dir: String,
}

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn is_process_elevated() -> bool {
    #[cfg(windows)]
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elev = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elev as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elev.TokenIsElevated != 0
    }
    #[cfg(not(windows))]
    false
}

#[cfg(windows)]
fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code).is_ok();
        let _ = CloseHandle(h);
        ok && code == 259 // STILL_ACTIVE
    }
}

#[cfg(windows)]
fn kill_pid(pid: u32) {
    if pid == 0 {
        return;
    }
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let _ = TerminateProcess(h, 0);
            let _ = CloseHandle(h);
        }
    }
}

#[cfg(windows)]
fn find_pids_by_name(target_names: &[&str]) -> Vec<u32> {
    let mut pids = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return pids;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
                if target_names.iter().any(|&t| t == name) {
                    pids.push(entry.th32ProcessID);
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    pids
}

fn read_voice_stt_pid(file_name: &str) -> Option<u32> {
    let base = dirs::data_local_dir()?;
    let path = base.join("voice-stt").join(file_name);
    let txt = std::fs::read_to_string(path).ok()?;
    let pid: u32 = txt.trim().parse().ok()?;
    #[cfg(windows)]
    if is_pid_alive(pid) {
        return Some(pid);
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
    }
    None
}

pub fn detect_legacy_v1() -> LegacyStatus {
    #[cfg(windows)]
    {
        let antimicrox_running = !find_pids_by_name(&["antimicrox.exe"]).is_empty();
        let kando_running = !find_pids_by_name(&["kando.exe"]).is_empty();
        let voice_py_running =
            read_voice_stt_pid("hotkey.pid").is_some() || read_voice_stt_pid("recorder.pid").is_some();
        LegacyStatus {
            antimicrox_running,
            kando_running,
            voice_py_running,
            any_running: antimicrox_running || kando_running || voice_py_running,
        }
    }
    #[cfg(not(windows))]
    LegacyStatus {
        antimicrox_running: false,
        kando_running: false,
        voice_py_running: false,
        any_running: false,
    }
}

pub fn stop_legacy_v1_processes() {
    #[cfg(windows)]
    {
        for pid in find_pids_by_name(&["antimicrox.exe", "kando.exe"]) {
            kill_pid(pid);
        }
        if let Some(pid) = read_voice_stt_pid("hotkey.pid") {
            kill_pid(pid);
        }
        if let Some(pid) = read_voice_stt_pid("recorder.pid") {
            kill_pid(pid);
        }
    }
}

pub fn is_ms_gamebar_silenced() -> bool {
    #[cfg(windows)]
    unsafe {
        let subkey = to_wide(r"Software\Classes\ms-gamebar\shell\open\command");
        let mut buf = [0u16; 260];
        let mut cb = (buf.len() * 2) as u32;
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR::null(),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut cb),
        );
        if status.is_ok() {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let val = String::from_utf16_lossy(&buf[..len]).to_ascii_lowercase();
            return val.contains("systray.exe");
        }
        false
    }
    #[cfg(not(windows))]
    false
}

pub fn set_ms_gamebar_silenced(enable: bool) -> Result<()> {
    #[cfg(windows)]
    unsafe {
        for proto in ["ms-gamebar", "ms-gamebaroverlay", "ms-gamingoverlay"] {
            if enable {
                let base = to_wide(&format!(r"Software\Classes\{proto}"));
                let mut hbase = HKEY::default();
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    PCWSTR(base.as_ptr()),
                    0,
                    None,
                    REG_OPTION_NON_VOLATILE,
                    KEY_WRITE,
                    None,
                    &mut hbase,
                    None,
                )
                .ok()?;
                let url_val = to_wide(&format!("URL:{proto}"));
                let _ = RegSetValueExW(
                    hbase,
                    PCWSTR::null(),
                    0,
                    REG_SZ,
                    Some(std::slice::from_raw_parts(url_val.as_ptr() as *const u8, url_val.len() * 2)),
                );
                let empty = to_wide("");
                for name in ["URL Protocol", "NoOpenWith"] {
                    let wname = to_wide(name);
                    let _ = RegSetValueExW(
                        hbase,
                        PCWSTR(wname.as_ptr()),
                        0,
                        REG_SZ,
                        Some(std::slice::from_raw_parts(empty.as_ptr() as *const u8, empty.len() * 2)),
                    );
                }
                let _ = windows::Win32::System::Registry::RegCloseKey(hbase);

                let cmd_sub = to_wide(&format!(r"Software\Classes\{proto}\shell\open\command"));
                let mut hcmd = HKEY::default();
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    PCWSTR(cmd_sub.as_ptr()),
                    0,
                    None,
                    REG_OPTION_NON_VOLATILE,
                    KEY_WRITE,
                    None,
                    &mut hcmd,
                    None,
                )
                .ok()?;
                let systray = to_wide(r#""C:\Windows\System32\systray.exe""#);
                let _ = RegSetValueExW(
                    hcmd,
                    PCWSTR::null(),
                    0,
                    REG_SZ,
                    Some(std::slice::from_raw_parts(systray.as_ptr() as *const u8, systray.len() * 2)),
                );
                let _ = windows::Win32::System::Registry::RegCloseKey(hcmd);
            } else {
                let cmd_sub = to_wide(&format!(r"Software\Classes\{proto}"));
                let _ = windows::Win32::System::Registry::RegDeleteTreeW(
                    HKEY_CURRENT_USER,
                    PCWSTR(cmd_sub.as_ptr()),
                );
                let _ = KEY_READ;
            }
        }
    }
    Ok(())
}

pub fn is_startup_task_registered() -> bool {
    let mut cmd = Command::new("schtasks.exe");
    cmd.args(["/Query", "/TN", STARTUP_TASK_NAME]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.output().map(|o| o.status.success()).unwrap_or(false)
}

fn register_startup_task_elevated(exe_path: &str) -> Result<()> {
    let tr = format!(r#""{exe_path}" --minimized"#);
    let mut cmd = Command::new("schtasks.exe");
    cmd.args([
        "/Create",
        "/TN",
        STARTUP_TASK_NAME,
        "/TR",
        &tr,
        "/SC",
        "ONLOGON",
        "/RL",
        "HIGHEST",
        "/F",
    ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(anyhow!(
            "schtasks create failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(())
}

fn unregister_startup_task_elevated() -> Result<()> {
    let mut cmd = Command::new("schtasks.exe");
    cmd.args(["/Delete", "/TN", STARTUP_TASK_NAME, "/F"]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(anyhow!(
            "schtasks delete failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(())
}

pub fn execute_elevated_op_direct(op: &ElevatedOp) -> Result<()> {
    match op {
        ElevatedOp::HidHideSetup { exe_path } => hidhide::apply_setup_elevated(exe_path),
        ElevatedOp::HidHideDevice { instance_id, hide } => {
            hidhide::set_device_hidden_elevated(instance_id, *hide)
        }
        ElevatedOp::HidHideCloak { enable } => hidhide::set_cloak_elevated(*enable),
        ElevatedOp::RegisterStartupTask { exe_path } => register_startup_task_elevated(exe_path),
        ElevatedOp::UnregisterStartupTask => unregister_startup_task_elevated(),
        ElevatedOp::StopLegacyAndSetupHidHide { exe_path } => {
            stop_legacy_v1_processes();
            if hidhide::cli_path().is_file() {
                hidhide::apply_setup_elevated(exe_path)?;
            }
            Ok(())
        }
    }
}

pub fn run_elevated_op(op: ElevatedOp) -> Result<()> {
    if is_process_elevated() {
        return execute_elevated_op_direct(&op);
    }

    #[cfg(windows)]
    {
        let json = serde_json::to_string(&op)?;
        let b64 = B64.encode(json.as_bytes());
        let exe = std::env::current_exe()?;
        let exe_w = to_wide(&exe.to_string_lossy());
        let params_w = to_wide(&format!("--elevated-op {b64}"));
        let verb_w = to_wide("runas");

        let mut sei = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: PCWSTR(verb_w.as_ptr()),
            lpFile: PCWSTR(exe_w.as_ptr()),
            lpParameters: PCWSTR(params_w.as_ptr()),
            nShow: SW_HIDE.0 as i32,
            ..Default::default()
        };

        unsafe {
            ShellExecuteExW(&mut sei).map_err(|e| anyhow!("UAC elevation cancelled or failed: {e}"))?;
            if !sei.hProcess.is_invalid() {
                WaitForSingleObject(sei.hProcess, INFINITE);
                let mut code = 1u32;
                let _ = GetExitCodeProcess(sei.hProcess, &mut code);
                let _ = CloseHandle(sei.hProcess);
                if code != 0 {
                    return Err(anyhow!("Elevated helper exited with code {code}"));
                }
            }
        }
        Ok(())
    }
    #[cfg(not(windows))]
    Err(anyhow!("Windows only"))
}

pub fn handle_elevated_cli_arg(b64: &str) -> i32 {
    let Ok(bytes) = B64.decode(b64) else {
        return 2;
    };
    let Ok(op) = serde_json::from_slice::<ElevatedOp>(&bytes) else {
        return 3;
    };
    match execute_elevated_op_direct(&op) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("Elevated operation failed: {e}");
            1
        }
    }
}

pub fn restore_legacy_v1() -> Result<()> {
    let mut c1 = Command::new("schtasks.exe");
    c1.args(["/Run", "/TN", "AntiMicroX Elevated"]);
    #[cfg(windows)]
    c1.creation_flags(CREATE_NO_WINDOW);
    let _ = c1.output();

    let mut c2 = Command::new("schtasks.exe");
    c2.args(["/Run", "/TN", "Voice Hotkey Elevated"]);
    #[cfg(windows)]
    c2.creation_flags(CREATE_NO_WINDOW);
    let _ = c2.output();

    if let Some(local) = dirs::data_local_dir() {
        let kando: PathBuf = local.join("kando").join("Kando.exe");
        if kando.is_file() {
            let mut c3 = Command::new(kando);
            #[cfg(windows)]
            c3.creation_flags(CREATE_NO_WINDOW);
            let _ = c3.spawn();
        }
    }
    Ok(())
}

pub fn query_system_status() -> SystemStatus {
    SystemStatus {
        is_elevated: is_process_elevated(),
        legacy: detect_legacy_v1(),
        ms_gamebar_silenced: is_ms_gamebar_silenced(),
        startup_task_registered: is_startup_task_registered(),
        exe_path: std::env::current_exe()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default(),
        config_dir: crate::config::config_dir().to_string_lossy().to_string(),
        models_dir: crate::config::models_dir().to_string_lossy().to_string(),
    }
}
