//! Small local settings file (default model, theme). Lives next to the
//! cached models in the app data directory; never leaves the device.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::models::{self, DEFAULT_MODEL_KEY};

/// Formats background-removal output can be saved in (see
/// [`crate::commands::write_output`]).
pub const EXPORT_FORMATS: &[&str] = &["png", "svg", "webp"];

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub selected_model: String,
    /// One of "system", "light", "dark".
    pub theme: String,
    /// One of [`EXPORT_FORMATS`]. Controls the format background-removal
    /// output is saved in (see [`crate::commands::write_output`]).
    #[serde(default = "default_export_format")]
    pub export_format: String,
    /// CPU parallelism: "4", "6", or "all".
    #[serde(default = "default_cpu_thread_mode")]
    pub cpu_thread_mode: String,
    /// Enable automatic cooldowns during batch processing.
    #[serde(default)]
    pub batch_rest_enabled: bool,
    /// Number of attempted images between cooldowns.
    #[serde(default = "default_batch_rest_every")]
    pub batch_rest_every: usize,
    /// Cooldown duration in seconds.
    #[serde(default = "default_batch_rest_seconds")]
    pub batch_rest_seconds: u64,
}

fn default_export_format() -> String {
    "png".to_string()
}

fn default_cpu_thread_mode() -> String {
    "4".to_string()
}

fn default_batch_rest_every() -> usize {
    10
}

fn default_batch_rest_seconds() -> u64 {
    30
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            selected_model: DEFAULT_MODEL_KEY.to_string(),
            theme: "system".to_string(),
            export_format: default_export_format(),
            cpu_thread_mode: default_cpu_thread_mode(),
            batch_rest_enabled: false,
            batch_rest_every: default_batch_rest_every(),
            batch_rest_seconds: default_batch_rest_seconds(),
        }
    }
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("could not resolve the app data directory: {e}"))?;
    Ok(dir.join("settings.json"))
}

pub fn load_settings(app: &AppHandle) -> Result<Settings, String> {
    let path = settings_path(app)?;
    let Ok(bytes) = std::fs::read(&path) else {
        return Ok(Settings::default());
    };
    let mut settings: Settings = serde_json::from_slice(&bytes).unwrap_or_default();

    // A settings file naming a model that no longer exists in the catalog
    // (e.g. after an app update) falls back to the default rather than
    // leaving the app pointed at nothing.
    if models::find_model(&settings.selected_model).is_none() {
        settings.selected_model = DEFAULT_MODEL_KEY.to_string();
    }
    if !["system", "light", "dark"].contains(&settings.theme.as_str()) {
        settings.theme = "system".to_string();
    }
    if !EXPORT_FORMATS.contains(&settings.export_format.as_str()) {
        settings.export_format = default_export_format();
    }
    if !["4", "6", "all"].contains(&settings.cpu_thread_mode.as_str()) {
        settings.cpu_thread_mode = default_cpu_thread_mode();
    }
    settings.batch_rest_every = settings.batch_rest_every.clamp(1, 1000);
    settings.batch_rest_seconds = settings.batch_rest_seconds.clamp(1, 3600);
    Ok(settings)
}

async fn save(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let path = settings_path(app)?;
    if let Some(dir) = path.parent() {
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|e| format!("could not create the app data directory: {e}"))?;
    }
    let bytes = serde_json::to_vec_pretty(settings)
        .map_err(|e| format!("could not serialize settings: {e}"))?;
    tokio::fs::write(&path, bytes)
        .await
        .map_err(|e| format!("could not write settings: {e}"))?;
    Ok(())
}

pub async fn set_selected_model(app: &AppHandle, key: &str) -> Result<Settings, String> {
    if models::find_model(key).is_none() {
        return Err(format!("unknown model \"{key}\""));
    }
    let mut settings = load_settings(app)?;
    settings.selected_model = key.to_string();
    save(app, &settings).await?;
    Ok(settings)
}

pub async fn set_theme(app: &AppHandle, theme: &str) -> Result<Settings, String> {
    if !["system", "light", "dark"].contains(&theme) {
        return Err(format!(
            "unknown theme \"{theme}\" (expected system, light, or dark)"
        ));
    }
    let mut settings = load_settings(app)?;
    settings.theme = theme.to_string();
    save(app, &settings).await?;
    Ok(settings)
}

pub async fn set_export_format(app: &AppHandle, export_format: &str) -> Result<Settings, String> {
    if !EXPORT_FORMATS.contains(&export_format) {
        return Err(format!(
            "unknown export format \"{export_format}\" (expected one of {EXPORT_FORMATS:?})"
        ));
    }
    let mut settings = load_settings(app)?;
    settings.export_format = export_format.to_string();
    save(app, &settings).await?;
    Ok(settings)
}

/// Updates CPU parallelism and batch cooldown preferences.
pub async fn set_processing_settings(
    app: &AppHandle,
    cpu_thread_mode: &str,
    batch_rest_enabled: bool,
    batch_rest_every: usize,
    batch_rest_seconds: u64,
) -> Result<Settings, String> {
    if !["4", "6", "all"].contains(&cpu_thread_mode) {
        return Err("CPU thread mode must be 4, 6, or all".to_string());
    }
    if !(1..=1000).contains(&batch_rest_every) {
        return Err("batch rest interval must be between 1 and 1000 images".to_string());
    }
    if !(1..=3600).contains(&batch_rest_seconds) {
        return Err("batch rest duration must be between 1 and 3600 seconds".to_string());
    }
    let mut settings = load_settings(app)?;
    settings.cpu_thread_mode = cpu_thread_mode.to_string();
    settings.batch_rest_enabled = batch_rest_enabled;
    settings.batch_rest_every = batch_rest_every;
    settings.batch_rest_seconds = batch_rest_seconds;
    save(app, &settings).await?;
    Ok(settings)
}
