//! Live CPU/RAM usage for the app process, shown in the footer.
//! Polled by the frontend so no background timer runs when the window is closed.

use std::sync::Mutex;

use serde::Serialize;
use sysinfo::{get_current_pid, ProcessesToUpdate, System};

pub struct SystemUsageState(Mutex<System>);

impl SystemUsageState {
    pub fn new() -> Self {
        Self(Mutex::new(System::new()))
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemUsage {
    pub cpu_percent: f32,
    pub ram_percent: f32,
}

#[tauri::command]
pub fn get_system_usage(state: tauri::State<SystemUsageState>) -> SystemUsage {
    let mut sys = state.0.lock().unwrap_or_else(|e| e.into_inner());

    // Refresh this process specifically. The global CPU counter is unreliable
    // on some Android builds and does not describe the app's own CPU load.
    let cpu_percent = match get_current_pid() {
        Ok(pid) => {
            sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
            sys.process(pid).map(|process| process.cpu_usage()).unwrap_or(0.0)
        }
        Err(_) => 0.0,
    };

    sys.refresh_memory();
    let ram_percent = if sys.total_memory() > 0 {
        (sys.used_memory() as f32 / sys.total_memory() as f32) * 100.0
    } else {
        0.0
    };

    SystemUsage { cpu_percent, ram_percent }
}
