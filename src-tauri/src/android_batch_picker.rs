//! Android Storage Access Framework folder picker for batch image input.

use tauri::{
    plugin::{Builder as PluginBuilder, TauriPlugin},
    Runtime,
};

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    PluginBuilder::new("batch_picker")
        .setup(|_app, api| {
            api.register_android_plugin("com.unbagrnd.app", "BatchPickerPlugin")
                .map_err(|e| e.to_string())?;
            Ok(())
        })
        .build()
}
