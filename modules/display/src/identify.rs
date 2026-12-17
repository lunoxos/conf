use gtk4::{Label, cairo, gdk, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

pub fn windows(labels: &[(String, String, String)]) -> Vec<gtk4::Window> {
    let Some(display) = gdk::Display::default() else {
        return Vec::new();
    };
    let monitors = display.monitors();
    (0..monitors.n_items())
        .filter_map(|index| monitors.item(index).and_downcast::<gdk::Monitor>())
        .filter_map(|monitor| {
            let connector = monitor.connector()?;
            let (_, number, name) = labels.iter().find(|(known, _, _)| *known == connector)?;
            Some(window(&monitor, number, name))
        })
        .collect()
}

fn window(monitor: &gdk::Monitor, number: &str, name: &str) -> gtk4::Window {
    let content = gtk4::Box::builder()
        .spacing(8)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(12)
        .margin_end(12)
        .build();
    content.append(&Label::builder().label(number).css_classes(["heading"]).build());
    content.append(&Label::new(Some(name)));
    let window = gtk4::Window::builder().child(&content).css_classes(["osd"]).build();
    window.init_layer_shell();
    window.set_layer(Layer::Overlay);
    window.set_monitor(Some(monitor));
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Left, true);
    window.set_margin(Edge::Top, 12);
    window.set_margin(Edge::Left, 12);
    window.set_keyboard_mode(KeyboardMode::None);
    window.set_namespace(Some("luconf-identify"));
    window.connect_realize(|window| {
        if let Some(surface) = window.surface() {
            surface.set_input_region(&cairo::Region::create());
        }
    });
    window.present();
    window
}
