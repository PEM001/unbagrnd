//! Live CPU/RAM usage for this application process, shown in the footer.
//! Polled by the frontend so no background timer runs when the window is closed.

use std::sync::Mutex;

use serde::Serialize;
use sysinfo::{get_current_pid, ProcessesToUpdate, System};

pub struct SystemUsageState(Mutex<System>);

impl SystemUsageState {
    pub fn new() -> Self {
        // Keep CPU topology initialized so process CPU can be normalized to
        // the total logical CPU capacity (0..100% for the whole device).
        Self(Mutex::new(System::new_all()))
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
    sys.refresh_cpu_usage();

    let (cpu_percent, process_memory) = match get_current_pid() {
        Ok(pid) => {
            sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
            match sys.process(pid) {
                Some(process) => {
                    let logical_cpus = sys.cpus().len().max(1) as f32;
                    // sysinfo reports process usage relative to one logical
                    // CPU; normalize it against the device's total capacity.
                    ((process.cpu_usage() / logical_cpus).clamp(0.0, 100.0), process.memory())
                }
                None => (0.0, 0),
            }
        }
        Err(_) => (0.0, 0),
    };

    let total_memory = sys.total_memory();
    let ram_percent = if total_memory > 0 {
        (process_memory as f32 / total_memory as f32 * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };

    SystemUsage { cpu_percent, ram_percent }
}
