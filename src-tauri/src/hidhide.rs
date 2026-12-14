use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    SetupDiGetDeviceInstanceIdW, SetupDiGetDeviceRegistryPropertyW, DIGCF_PRESENT,
    GUID_DEVCLASS_HIDCLASS, SPDRP_DEVICEDESC, SPDRP_FRIENDLYNAME, SP_DEVINFO_DATA,
};
#[cfg(windows)]
use windows::Win32::Foundation::HWND;

pub const HIDHIDE_CLI_PATH: &str = r"C:\Program Files\Nefarius Software Solutions\HidHide\x64\HidHideCLI.exe";
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HidControllerDevice {
    pub instance_id: String,
    pub friendly_name: String,
    pub hidden: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HidHideStatus {
    pub cli_installed: bool,
    pub cli_path: String,
    pub is_elevated: bool,
    pub cloak_enabled: Option<bool>,
    pub current_exe_whitelisted: Option<bool>,
    pub whitelisted_apps: Vec<String>,
    pub devices: Vec<HidControllerDevice>,
    pub error: Option<String>,
}

pub fn cli_path() -> PathBuf {
    PathBuf::from(HIDHIDE_CLI_PATH)
}

#[cfg(windows)]
fn get_device_prop(
    dev_info: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    dev_data: &mut SP_DEVINFO_DATA,
    prop: windows::Win32::Devices::DeviceAndDriverInstallation::SETUP_DI_REGISTRY_PROPERTY,
) -> Option<String> {
    let mut buf = [0u16; 512];
    let mut req = 0u32;
    let ok = unsafe {
        SetupDiGetDeviceRegistryPropertyW(
            dev_info,
            dev_data,
            prop,
            None,
            Some(std::slice::from_raw_parts_mut(
                buf.as_mut_ptr() as *mut u8,
                buf.len() * 2,
            )),
            Some(&mut req),
        )
        .is_ok()
    };
    if !ok {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..len]).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

pub fn enumerate_hid_controllers() -> Vec<HidControllerDevice> {
    let mut out = Vec::new();
    #[cfg(windows)]
    unsafe {
        let Ok(dev_info) = SetupDiGetClassDevsW(
            Some(&GUID_DEVCLASS_HIDCLASS),
            None,
            HWND::default(),
            DIGCF_PRESENT,
        ) else {
            return out;
        };

        let mut idx = 0u32;
        loop {
            let mut dev_data = SP_DEVINFO_DATA {
                cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInfo(dev_info, idx, &mut dev_data).is_err() {
                break;
            }
            idx += 1;

            let mut id_buf = [0u16; 512];
            if SetupDiGetDeviceInstanceIdW(dev_info, &dev_data, Some(&mut id_buf), None).is_err() {
                continue;
            }
            let id_len = id_buf.iter().position(|&c| c == 0).unwrap_or(id_buf.len());
            let instance_id = String::from_utf16_lossy(&id_buf[..id_len]);
            if !instance_id.to_ascii_uppercase().starts_with(r"HID\") {
                continue;
            }

            let name = get_device_prop(dev_info, &mut dev_data, SPDRP_FRIENDLYNAME)
                .or_else(|| get_device_prop(dev_info, &mut dev_data, SPDRP_DEVICEDESC))
                .unwrap_or_else(|| instance_id.clone());

            let lower = name.to_ascii_lowercase();
            let id_lower = instance_id.to_ascii_lowercase();
            if lower.contains("game controller")
                || lower.contains("xbox")
                || lower.contains("easysmx")
                || lower.contains("gamepad")
                || id_lower.contains("ig_")
            {
                out.push(HidControllerDevice {
                    instance_id,
                    friendly_name: name,
                    hidden: false,
                });
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(dev_info);
    }
    out
}

fn run_cli(args: &[&str]) -> Result<String> {
    let cli = cli_path();
    if !cli.is_file() {
        return Err(anyhow!("HidHideCLI.exe not found at {}", cli.display()));
    }
    let mut cmd = Command::new(cli);
    cmd.args(args);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let output = cmd.output()?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !output.status.success() {
        let msg = if stderr.is_empty() { stdout } else { stderr };
        return Err(anyhow!("HidHideCLI {:?} failed: {}", args, msg));
    }
    Ok(stdout)
}

pub fn query_status(is_elevated: bool) -> HidHideStatus {
    let cli = cli_path();
    let cli_installed = cli.is_file();
    let mut devices = enumerate_hid_controllers();

    if !cli_installed {
        return HidHideStatus {
            cli_installed: false,
            cli_path: HIDHIDE_CLI_PATH.to_string(),
            is_elevated,
            cloak_enabled: None,
            current_exe_whitelisted: None,
            whitelisted_apps: vec![],
            devices,
            error: Some("HidHide driver/CLI not installed.".into()),
        };
    }

    if !is_elevated {
        return HidHideStatus {
            cli_installed: true,
            cli_path: HIDHIDE_CLI_PATH.to_string(),
            is_elevated: false,
            cloak_enabled: None,
            current_exe_whitelisted: None,
            whitelisted_apps: vec![],
            devices,
            error: None,
        };
    }

    let cloak_enabled = run_cli(&["--cloak-state"])
        .ok()
        .map(|s| s.to_ascii_lowercase().contains("on") || s.to_ascii_lowercase().contains("true"));

    let whitelisted_apps = run_cli(&["--app-list"])
        .map(|s| {
            s.lines()
                .map(|l| l.trim().trim_matches('"').to_string())
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let hidden_raw = run_cli(&["--dev-list"]).unwrap_or_default();
    let hidden_lower = hidden_raw.to_ascii_lowercase();
    for dev in &mut devices {
        if hidden_lower.contains(&dev.instance_id.to_ascii_lowercase()) {
            dev.hidden = true;
        }
    }

    let cur_exe = std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let current_exe_whitelisted = if cur_exe.is_empty() {
        None
    } else {
        Some(
            whitelisted_apps
                .iter()
                .any(|a| a.to_ascii_lowercase().contains("controller-mark2") || a.to_ascii_lowercase() == cur_exe),
        )
    };

    HidHideStatus {
        cli_installed: true,
        cli_path: HIDHIDE_CLI_PATH.to_string(),
        is_elevated: true,
        cloak_enabled,
        current_exe_whitelisted,
        whitelisted_apps,
        devices,
        error: None,
    }
}

pub fn apply_setup_elevated(exe_path: &str) -> Result<()> {
    run_cli(&["--app-reg", exe_path])?;
    for dev in enumerate_hid_controllers() {
        let _ = run_cli(&["--dev-hide", &dev.instance_id]);
    }
    let _ = run_cli(&["--inv-off"]);
    run_cli(&["--cloak-on"])?;
    Ok(())
}

pub fn set_device_hidden_elevated(instance_id: &str, hide: bool) -> Result<()> {
    let flag = if hide { "--dev-hide" } else { "--dev-unhide" };
    run_cli(&[flag, instance_id])?;
    Ok(())
}

pub fn set_cloak_elevated(enable: bool) -> Result<()> {
    let flag = if enable { "--cloak-on" } else { "--cloak-off" };
    run_cli(&[flag])?;
    Ok(())
}
