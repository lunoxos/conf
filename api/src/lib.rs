use gtk4::{gio, glib};

pub fn plugin_settings(plugin: &str) -> Option<gio::Settings> {
    let id = format!("org.lunox.plugins.{plugin}");
    let system = gio::SettingsSchemaSource::default();
    let schema = std::iter::once(glib::user_data_dir())
        .chain(glib::system_data_dirs())
        .map(|dir| dir.join("lunox").join("plugins").join(plugin))
        .filter_map(|dir| gio::SettingsSchemaSource::from_directory(dir, system.as_ref(), false).ok())
        .find_map(|source| source.lookup(&id, false))
        .or_else(|| system.as_ref()?.lookup(&id, true));
    settings(schema, &id)
}

pub fn system_settings(id: &str) -> Option<gio::Settings> {
    settings(gio::SettingsSchemaSource::default().and_then(|source| source.lookup(id, true)), id)
}

fn settings(schema: Option<gio::SettingsSchema>, id: &str) -> Option<gio::Settings> {
    let Some(schema) = schema else {
        eprintln!("luconf: the schema {id} is not installed");
        return None;
    };
    Some(gio::Settings::new_full(&schema, None::<&gio::SettingsBackend>, None))
}
