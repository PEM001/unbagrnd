//! Android foreground-service bridge used only while a batch is running.

use tauri::{
    plugin::{Builder as PluginBuilder, PluginHandle, TauriPlugin},
    AppHandle, Manager, Runtime,
};

struct BatchKeepAliveHandle<R: Runtime>(PluginHandle<R>);

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    PluginBuilder::new("batch-keepalive")
        .setup(|app, api| {
            let handle = api
                .register_android_plugin("com.unbagrnd.app", "BatchKeepAlivePlugin")
                .map_err(|e| e.to_string())?;
            app.manage(BatchKeepAliveHandle(handle));
            Ok(())
        })
        .build()
}

pub fn start<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    app.state::<BatchKeepAliveHandle<R>>()
        .0
        .run_mobile_plugin::<serde_json::Value>("startBatch", serde_json::json!({}))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn stop<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    app.state::<BatchKeepAliveHandle<R>>()
        .0
        .run_mobile_plugin::<serde_json::Value>("stopBatch", serde_json::json!({}))
        .map(|_| ())
        .map_err(|e| e.to_string())
}
