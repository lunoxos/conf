mod catalog;

use catalog::Theme;
use gtk4::{
    Builder, DropDown, IconLookupFlags, IconTheme, Image, Label, ListItem, Picture, SignalListItemFactory, StringList,
    Switch, TextDirection, gdk, gio, glib, prelude::*,
};
use std::{cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc};

const PREVIEW_SIZE: i32 = 24;
const ICON_PREVIEW: [&str; 5] = ["folder", "user-trash", "text-x-generic", "audio-x-generic", "image-x-generic"];
const CURSOR_PREVIEW: [&[&str]; 4] = [&["default", "left_ptr"], &["pointer", "hand2"], &["text", "xterm"], &["wait", "watch"]];
const COLOR_SCHEMES: [&str; 3] = ["prefer-dark", "prefer-light", "default"];

#[derive(Clone, Copy)]
enum Kind {
    Cursor,
    Gtk,
    Icons,
}

pub fn setup(builder: &Builder) {
    let Some(interface) = lunox_conf::system_settings("org.gnome.desktop.interface") else {
        return;
    };
    for (id, key, themes, kind) in [
        ("cursor-theme", "cursor-theme", catalog::cursor_themes(), Kind::Cursor),
        ("gtk-theme", "gtk-theme", catalog::gtk_themes(), Kind::Gtk),
        ("icon-theme", "icon-theme", catalog::icon_themes(), Kind::Icons),
    ] {
        if let Some(dropdown) = builder.object::<DropDown>(id) {
            theme_choice(&interface, key, &dropdown, Rc::new(themes), kind);
        }
    }
    settings_tab(builder, &interface);
}

fn theme_choice(interface: &gio::Settings, key: &str, dropdown: &DropDown, themes: Rc<Vec<Theme>>, kind: Kind) {
    let ids: Vec<&str> = themes.iter().map(|theme| theme.id.as_str()).collect();
    dropdown.set_model(Some(&StringList::new(&ids)));
    dropdown.set_factory(Some(&preview_factory(themes.clone(), kind)));
    let lookup = themes.clone();
    interface
        .bind(key, dropdown, "selected")
        .mapping(move |variant, _| {
            let id = variant.str()?;
            let index = lookup.iter().position(|theme| theme.id == id).map_or(gtk4::INVALID_LIST_POSITION, |index| index as u32);
            Some(index.to_value())
        })
        .set_mapping(move |value, _| themes.get(value.get::<u32>().ok()? as usize).map(|theme| theme.id.to_variant()))
        .build();
}

fn preview_factory(themes: Rc<Vec<Theme>>, kind: Kind) -> SignalListItemFactory {
    let icon_themes: Rc<RefCell<HashMap<String, IconTheme>>> = Rc::default();
    let factory = SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<ListItem>() else {
            return;
        };
        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
        row.append(&gtk4::Box::new(gtk4::Orientation::Horizontal, 4));
        row.append(&Label::builder().xalign(0.0).build());
        item.set_child(Some(&row));
    });
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<ListItem>() else {
            return;
        };
        let Some(theme) = themes.get(item.position() as usize) else {
            return;
        };
        let Some(row) = item.child() else {
            return;
        };
        let (Some(preview), Some(label)) = (
            row.first_child().and_downcast::<gtk4::Box>(),
            row.last_child().and_downcast::<Label>(),
        ) else {
            return;
        };
        label.set_label(&theme.name);
        while let Some(old) = preview.first_child() {
            preview.remove(&old);
        }
        match kind {
            Kind::Icons => {
                let mut cache = icon_themes.borrow_mut();
                let icons = cache.entry(theme.id.clone()).or_insert_with(|| {
                    let icons = IconTheme::new();
                    icons.set_theme_name(Some(&theme.id));
                    icons
                });
                let example = catalog::example_icon(theme);
                let names: Vec<&str> = example.as_deref().map_or(ICON_PREVIEW.to_vec(), |name| vec![name]);
                for name in names {
                    let paintable = icons.lookup_icon(name, &[], PREVIEW_SIZE, 1, TextDirection::None, IconLookupFlags::empty());
                    preview.append(&Image::builder().paintable(&paintable).pixel_size(PREVIEW_SIZE).build());
                }
            }
            Kind::Cursor => {
                for names in CURSOR_PREVIEW {
                    if let Some(texture) = catalog::cursor_file(theme, names).and_then(|path| cursor_texture(&path)) {
                        preview.append(&Image::builder().paintable(&texture).pixel_size(PREVIEW_SIZE).build());
                    }
                }
            }
            Kind::Gtk => match catalog::thumbnail(theme) {
                Some(path) => {
                    let picture = Picture::for_filename(path);
                    picture.set_size_request(PREVIEW_SIZE * 3, PREVIEW_SIZE * 2);
                    preview.append(&picture);
                }
                None => preview.append(&Image::builder().icon_name("image-missing").pixel_size(PREVIEW_SIZE * 2).build()),
            },
        }
    });
    factory
}

fn cursor_texture(path: &std::path::Path) -> Option<gdk::Texture> {
    let bytes = std::fs::read(path).ok()?;
    let (width, height, pixels) = catalog::xcursor_image(&bytes, PREVIEW_SIZE as u32)?;
    let texture = gdk::MemoryTexture::new(
        width as i32,
        height as i32,
        gdk::MemoryFormat::B8g8r8a8Premultiplied,
        &glib::Bytes::from_owned(pixels),
        width as usize * 4,
    );
    Some(texture.upcast())
}

fn gtk_settings(version: &str) -> PathBuf {
    glib::user_config_dir().join(version).join("settings.ini")
}

fn gtk_css(version: &str) -> PathBuf {
    glib::user_config_dir().join(version).join("gtk.css")
}

fn settings_tab(builder: &Builder, interface: &gio::Settings) {
    if let Some(dark) = builder.object::<glib::Object>("dark-mode") {
        interface
            .bind("color-scheme", &dark, "selected")
            .mapping(|variant, _| {
                let scheme = variant.str()?;
                COLOR_SCHEMES.iter().position(|known| *known == scheme).map(|index| (index as u32).to_value())
            })
            .set_mapping(|value, _| COLOR_SCHEMES.get(value.get::<u32>().ok()? as usize).map(|scheme| (*scheme).to_variant()))
            .build();
    }
    if let Some(overlay) = builder.object::<glib::Object>("overlay-scrolling") {
        interface.bind("overlay-scrolling", &overlay, "active").build();
    }
    for (id, key, default, versions) in [
        ("menu-images", "gtk-menu-images", false, &["gtk-3.0"][..]),
        ("button-images", "gtk-button-images", false, &["gtk-3.0"][..]),
        ("warp-slider", "gtk-primary-button-warps-slider", true, &["gtk-3.0", "gtk-4.0"][..]),
    ] {
        let Some(switch) = builder.object::<Switch>(id) else {
            continue;
        };
        switch.set_active(catalog::read_bool(&gtk_settings(versions[0]), key, default));
        switch.connect_active_notify(move |switch| {
            for version in versions {
                if let Err(error) = catalog::write_bool(&gtk_settings(version), key, switch.is_active()) {
                    eprintln!("luconf: cannot write {key} to {version}/settings.ini: {error}");
                }
            }
        });
    }
    scrollbar_width(builder);
}

fn scrollbar_width(builder: &Builder) {
    let (Some(override_switch), Some(width)) =
        (builder.object::<Switch>("scrollbar-override"), builder.object::<gtk4::Adjustment>("scrollbar-width"))
    else {
        return;
    };
    let current = std::fs::read_to_string(gtk_css("gtk-3.0")).ok().and_then(|css| catalog::scrollbar_width(&css));
    override_switch.set_active(current.is_some());
    width.set_value(current.unwrap_or(10.0));
    let write = {
        let override_switch = override_switch.clone();
        let width = width.clone();
        move || {
            let wanted = override_switch.is_active().then(|| width.value().round());
            for version in ["gtk-3.0", "gtk-4.0"] {
                let path = gtk_css(version);
                let css = std::fs::read_to_string(&path).unwrap_or_default();
                let updated = catalog::with_scrollbar_width(&css, wanted);
                if updated == css {
                    continue;
                }
                let written = path
                    .parent()
                    .map_or(Ok(()), std::fs::create_dir_all)
                    .and_then(|()| std::fs::write(&path, updated));
                if let Err(error) = written {
                    eprintln!("luconf: cannot write {}: {error}", path.display());
                }
            }
        }
    };
    let write = Rc::new(write);
    {
        let write = write.clone();
        override_switch.connect_active_notify(move |_| write());
    }
    width.connect_value_changed(move |_| write());
}
