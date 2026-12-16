use crate::config::{RuntimeState, SharedState};
use crate::input_sim;
use anyhow::Result;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

#[cfg(windows)]
use windows::Win32::Foundation::{HWND, POINT};
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow, SetCursorPos, SetForegroundWindow};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KandoMenuFile {
    pub version: String,
    pub menus: Vec<MenuEntry>,
    #[serde(default)]
    pub collections: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuEntry {
    pub root: MenuNode,
    #[serde(default)]
    pub shortcut: String,
    #[serde(default, rename = "shortcutID")]
    pub shortcut_id: String,
    #[serde(default)]
    pub use_fixed_position: bool,
    #[serde(default)]
    pub fixed_menu_position: Option<FixedPos>,
    #[serde(default)]
    pub anchored: bool,
    #[serde(default)]
    pub hover_mode: bool,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FixedPos {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuNode {
    pub name: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub icon_theme: String,
    #[serde(rename = "type")]
    pub node_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<MenuNode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_workflow: Option<Workflow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activate_workflow: Option<Workflow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub select_workflow: Option<Workflow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workflow {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quick_select_key: Option<String>,
    #[serde(default)]
    pub actions: Vec<WorkflowAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowAction {
    #[serde(rename = "type")]
    pub action_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hotkey: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WheelViewState {
    pub open: bool,
    pub menu_name: String,
    pub current_title: String,
    pub path: Vec<usize>,
    pub depth: usize,
    pub selected_index: Option<usize>,
    pub items: Vec<WheelItemView>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WheelItemView {
    pub index: usize,
    pub name: String,
    pub icon: String,
    pub icon_theme: String,
    pub node_type: String,
    pub angle: f64,
    pub hotkey: Option<String>,
    pub quick_select_key: Option<String>,
}

struct WheelSession {
    path: Vec<usize>,
    prev_hwnd: isize,
    center_x: i32,
    center_y: i32,
    selected_index: Option<usize>,
    last_nav_at: Option<Instant>,
}

static SESSION: OnceLock<Mutex<WheelSession>> = OnceLock::new();

fn session() -> &'static Mutex<WheelSession> {
    SESSION.get_or_init(|| {
        Mutex::new(WheelSession {
            path: Vec::new(),
            prev_hwnd: 0,
            center_x: 0,
            center_y: 0,
            selected_index: Some(0),
            last_nav_at: None,
        })
    })
}

fn current_node_at<'a>(root: &'a MenuNode, path: &[usize]) -> &'a MenuNode {
    let mut node = root;
    for &idx in path {
        if let Some(child) = node.children.get(idx) {
            node = child;
        } else {
            break;
        }
    }
    node
}

fn build_view_state(
    state: &RuntimeState,
    open: bool,
    path: &[usize],
    selected_index: Option<usize>,
) -> WheelViewState {
    let menus = state.menus.read();
    let Some(menu) = menus.menus.first() else {
        return WheelViewState {
            open,
            menu_name: "Empty".into(),
            current_title: "Empty".into(),
            path: vec![],
            depth: 0,
            selected_index: None,
            items: vec![],
        };
    };

    let current = current_node_at(&menu.root, path);
    let count = current.children.len().max(1);
    let items: Vec<WheelItemView> = current
        .children
        .iter()
        .enumerate()
        .map(|(i, child)| {
            let angle = child
                .angle
                .unwrap_or_else(|| (i as f64) * (360.0 / count as f64));
            let hotkey = child.select_workflow.as_ref().and_then(|wf| {
                wf.actions
                    .iter()
                    .find(|a| a.action_type == "simulate-hotkey")
                    .and_then(|a| a.hotkey.clone())
            });
            let quick_select_key = child
                .select_workflow
                .as_ref()
                .and_then(|wf| wf.quick_select_key.clone())
                .or_else(|| {
                    child
                        .open_workflow
                        .as_ref()
                        .and_then(|wf| wf.quick_select_key.clone())
                });
            WheelItemView {
                index: i,
                name: child.name.clone(),
                icon: child.icon.clone(),
                icon_theme: child.icon_theme.clone(),
                node_type: child.node_type.clone(),
                angle,
                hotkey,
                quick_select_key,
            }
        })
        .collect();

    let sel = selected_index.filter(|&i| i < items.len());

    WheelViewState {
        open,
        menu_name: menu.root.name.clone(),
        current_title: current.name.clone(),
        path: path.to_vec(),
        depth: path.len(),
        selected_index: sel,
        items,
    }
}

pub fn emit_wheel_state(app: &AppHandle, state: &RuntimeState, open: bool) {
    let (path, sel) = {
        let s = session().lock();
        (s.path.clone(), s.selected_index)
    };
    let payload = build_view_state(state, open, &path, sel);
    let _ = app.emit_to("wheel", "wheel-state", &payload);
}

#[cfg(windows)]
fn position_wheel_window(app: &AppHandle, warp_mouse: bool) -> (i32, i32) {
    let Some(win) = app.get_webview_window("wheel") else {
        return (0, 0);
    };
    let size = win
        .outer_size()
        .unwrap_or(tauri::PhysicalSize::new(720, 720));
    let w = size.width as i32;
    let h = size.height as i32;

    let mut pt = POINT { x: 640, y: 360 };
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }

    let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (work_left, work_top, work_right, work_bottom) =
        if unsafe { GetMonitorInfoW(hmon, &mut mi).as_bool() } {
            (
                mi.rcWork.left,
                mi.rcWork.top,
                mi.rcWork.right,
                mi.rcWork.bottom,
            )
        } else {
            (0, 0, 1920, 1080)
        };

    let mut left = pt.x - w / 2;
    let mut top = pt.y - h / 2;
    if left < work_left {
        left = work_left;
    }
    if top < work_top {
        top = work_top;
    }
    if left + w > work_right {
        left = (work_right - w).max(work_left);
    }
    if top + h > work_bottom {
        top = (work_bottom - h).max(work_top);
    }

    let cx = left + w / 2;
    let cy = top + h / 2;
    let _ = win.set_position(tauri::PhysicalPosition::new(left, top));
    if warp_mouse && (cx != pt.x || cy != pt.y) {
        unsafe {
            let _ = SetCursorPos(cx, cy);
        }
    }
    (cx, cy)
}

#[cfg(not(windows))]
fn position_wheel_window(_app: &AppHandle, _warp_mouse: bool) -> (i32, i32) {
    (0, 0)
}

pub fn open_wheel(app: &AppHandle, state: &SharedState) {
    let warp_mouse = state.settings.read().wheel_warp_mouse;
    #[cfg(windows)]
    let prev_hwnd = unsafe { GetForegroundWindow().0 as isize };
    #[cfg(not(windows))]
    let prev_hwnd = 0isize;

    let (cx, cy) = position_wheel_window(app, warp_mouse);
    {
        let mut s = session().lock();
        s.path.clear();
        s.prev_hwnd = prev_hwnd;
        s.center_x = cx;
        s.center_y = cy;
        s.selected_index = Some(0);
        s.last_nav_at = Some(Instant::now());
    }

    state.wheel_open.store(true, Ordering::SeqCst);
    emit_wheel_state(app, state, true);
    if let Some(win) = app.get_webview_window("wheel") {
        let _ = win.show();
    }
}

pub fn close_wheel(app: &AppHandle, state: &SharedState) {
    state.wheel_open.store(false, Ordering::SeqCst);
    {
        let mut s = session().lock();
        s.path.clear();
    }
    if let Some(win) = app.get_webview_window("wheel") {
        let _ = win.hide();
    }
    emit_wheel_state(app, state, false);
}

pub fn toggle_wheel(app: &AppHandle, state: &SharedState) {
    if state.wheel_open.load(Ordering::SeqCst) {
        close_wheel(app, state);
    } else {
        open_wheel(app, state);
    }
}

pub fn go_back(app: &AppHandle, state: &SharedState) {
    if !state.wheel_open.load(Ordering::SeqCst) {
        return;
    }
    let popped = {
        let mut s = session().lock();
        if let Some(prev) = s.last_nav_at {
            if prev.elapsed() < Duration::from_millis(220) {
                return;
            }
        }
        s.last_nav_at = Some(Instant::now());
        s.selected_index = Some(0);
        s.path.pop().is_some()
    };
    if popped {
        let warp = state.settings.read().wheel_warp_mouse;
        if warp {
            let (cx, cy) = {
                let s = session().lock();
                (s.center_x, s.center_y)
            };
            #[cfg(windows)]
            if cx != 0 || cy != 0 {
                unsafe {
                    let _ = SetCursorPos(cx, cy);
                }
            }
        }
        emit_wheel_state(app, state, true);
    } else {
        close_wheel(app, state);
    }
}

pub fn step_selection(app: &AppHandle, state: &SharedState, delta: isize) {
    if !state.wheel_open.load(Ordering::SeqCst) {
        return;
    }
    let count = {
        let menus = state.menus.read();
        let Some(menu) = menus.menus.first() else {
            return;
        };
        let path = session().lock().path.clone();
        current_node_at(&menu.root, &path).children.len()
    };
    if count == 0 {
        return;
    }
    {
        let mut s = session().lock();
        let next = match s.selected_index {
            None => {
                if delta >= 0 {
                    0
                } else {
                    count - 1
                }
            }
            Some(cur) => {
                let c = count as isize;
                (((cur as isize + delta) % c + c) % c) as usize
            }
        };
        s.selected_index = Some(next);
    }
    emit_wheel_state(app, state, true);
}

pub fn activate_selected(app: &AppHandle, state: &SharedState) -> Result<()> {
    if !state.wheel_open.load(Ordering::SeqCst) {
        return Ok(());
    }
    let idx = session().lock().selected_index.unwrap_or(0);
    activate_node(app, state, idx)
}

fn ensure_prev_foreground(prev_hwnd: isize) {
    #[cfg(windows)]
    if prev_hwnd != 0 {
        unsafe {
            let cur = GetForegroundWindow().0 as isize;
            if cur != prev_hwnd {
                let _ = SetForegroundWindow(HWND(prev_hwnd as *mut std::ffi::c_void));
            }
        }
    }
}

pub fn activate_node(app: &AppHandle, state: &SharedState, child_index: usize) -> Result<()> {
    {
        let mut s = session().lock();
        if let Some(prev) = s.last_nav_at {
            if prev.elapsed() < Duration::from_millis(220) {
                return Ok(());
            }
        }
        s.last_nav_at = Some(Instant::now());
    }
    let (node_type, actions, warp_mouse, prev_hwnd) = {
        let menus = state.menus.read();
        let Some(menu) = menus.menus.first() else {
            return Ok(());
        };
        let path = session().lock().path.clone();
        let current = current_node_at(&menu.root, &path);
        let Some(target) = current.children.get(child_index) else {
            return Ok(());
        };
        let acts = target
            .select_workflow
            .as_ref()
            .map(|wf| wf.actions.clone())
            .unwrap_or_default();
        let warp = state.settings.read().wheel_warp_mouse;
        let prev = session().lock().prev_hwnd;
        (target.node_type.clone(), acts, warp, prev)
    };

    if node_type == "submenu" {
        let (cx, cy) = {
            let mut s = session().lock();
            s.path.push(child_index);
            s.selected_index = Some(0);
            (s.center_x, s.center_y)
        };
        #[cfg(windows)]
        if warp_mouse && (cx != 0 || cy != 0) {
            unsafe {
                let _ = SetCursorPos(cx, cy);
            }
        }
        emit_wheel_state(app, state, true);
        return Ok(());
    }

    let has_close_menu = actions.iter().any(|a| a.action_type == "close-menu");
    let has_close_submenu = actions.iter().any(|a| a.action_type == "close-submenu");

    if has_close_menu {
        close_wheel(app, state);
        ensure_prev_foreground(prev_hwnd);
        thread::sleep(Duration::from_millis(18));
    } else if has_close_submenu {
        go_back(app, state);
    } else {
        ensure_prev_foreground(prev_hwnd);
    }

    let hotkeys: Vec<String> = actions
        .into_iter()
        .filter(|a| a.action_type == "simulate-hotkey")
        .filter_map(|a| a.hotkey)
        .collect();

    if !hotkeys.is_empty() {
        let app_clone = app.clone();
        let state_clone = state.clone();
        thread::spawn(move || {
            for hk in hotkeys {
                if let Err(err) = input_sim::execute_kando_hotkey(&hk) {
                    state_clone.log_and_emit(
                        &app_clone,
                        "wheel",
                        format!("Hotkey '{hk}' failed: {err}"),
                    );
                } else {
                    state_clone.log_and_emit(&app_clone, "wheel", format!("Executed {hk}"));
                }
            }
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DEFAULT_MENUS_JSON;

    fn collect_hotkeys(node: &MenuNode, out: &mut Vec<String>) {
        if let Some(wf) = &node.select_workflow {
            for act in &wf.actions {
                if act.action_type == "simulate-hotkey" {
                    if let Some(hk) = &act.hotkey {
                        out.push(hk.clone());
                    }
                }
            }
        }
        for child in &node.children {
            collect_hotkeys(child, out);
        }
    }

    #[test]
    fn parses_default_menus_and_all_hotkeys() {
        let parsed: KandoMenuFile =
            serde_json::from_str(DEFAULT_MENUS_JSON).expect("parse menus.json");
        assert_eq!(parsed.menus.len(), 1);
        let root = &parsed.menus[0].root;
        assert_eq!(root.name, "Daily Wheel");

        let kb = root
            .children
            .iter()
            .find(|c| c.name == "Keyboard")
            .expect("Keyboard submenu");
        assert_eq!(kb.children[0].angle, Some(270.0));
        assert_eq!(kb.children[1].angle, Some(315.0));
        assert_eq!(kb.children[2].angle, Some(45.0));
        assert_eq!(kb.children[3].angle, Some(90.0));
        assert_eq!(kb.children[4].angle, Some(180.0));

        let mut hotkeys = Vec::new();
        collect_hotkeys(root, &mut hotkeys);
        assert!(hotkeys.len() > 40);
        for hk in hotkeys {
            input_sim::parse_kando_hotkey(&hk)
                .unwrap_or_else(|e| panic!("failed parsing Kando hotkey '{}': {}", hk, e));
        }
    }
}
