use gtk4::{Builder, glib, prelude::*};

const SWITCHES: [(&str, &str); 7] = [
    ("animations", "animations"),
    ("dialogs", "dialog-animations"),
    ("menus", "menu-animations"),
    ("startup", "startup-animation"),
    ("scroll-fade", "scroll-fade"),
    ("windows", "window-animations"),
    ("resize", "resize-animation"),
];
const SPEEDS: [&str; 3] = ["slower", "medium", "faster"];

pub fn setup(builder: &Builder) {
    let Some(settings) = lunox_conf::system_settings("org.lunox.compositor") else {
        return;
    };
    for (id, key) in SWITCHES {
        if let Some(switch) = builder.object::<glib::Object>(id) {
            settings.bind(key, &switch, "active").build();
        }
    }
    if let Some(speed) = builder.object::<glib::Object>("speed") {
        settings
            .bind("window-animation-speed", &speed, "value")
            .mapping(|variant, _| {
                let speed = variant.str()?;
                SPEEDS.iter().position(|known| *known == speed).map(|index| (index as f64).to_value())
            })
            .set_mapping(|value, _| {
                let index = value.get::<f64>().ok()?.round().clamp(0.0, 2.0) as usize;
                Some(SPEEDS[index].to_variant())
            })
            .build();
    }
}
