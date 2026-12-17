use super::{Theme, example_icon, list, read_bool, scrollbar_width, with_scrollbar_width, write_bool, xcursor_image};

fn xcursor(images: &[(u32, u32, u32)]) -> Vec<u8> {
    let mut bytes = b"Xcur".to_vec();
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(0x10000u32.to_le_bytes());
    bytes.extend((images.len() as u32).to_le_bytes());
    let mut position = 16 + images.len() * 12;
    let mut chunks = Vec::new();
    for &(size, width, height) in images {
        bytes.extend(0xfffd_0002u32.to_le_bytes());
        bytes.extend(size.to_le_bytes());
        bytes.extend((position as u32).to_le_bytes());
        let mut chunk = Vec::new();
        for value in [36, 0xfffd_0002, size, 1, width, height, 0, 0, 0] {
            chunk.extend(u32::to_le_bytes(value));
        }
        chunk.extend(std::iter::repeat_n(size as u8, (width * height * 4) as usize));
        position += chunk.len();
        chunks.extend(chunk);
    }
    bytes.extend(chunks);
    bytes
}

#[test]
fn xcursor_files_give_the_image_closest_to_the_wanted_size() {
    let bytes = xcursor(&[(24, 2, 3), (48, 4, 4)]);
    let (width, height, pixels) = xcursor_image(&bytes, 32).unwrap();
    assert_eq!((width, height, pixels.len()), (2, 3, 24));
    assert!(pixels.iter().all(|&byte| byte == 24));
    assert_eq!(xcursor_image(&bytes, 40).map(|image| image.0), Some(4));
    assert_eq!(xcursor_image(b"not a cursor", 24), None);
    assert_eq!(xcursor_image(&bytes[..bytes.len() - 1], 48), None);
}

#[test]
fn the_scrollbar_block_is_added_read_and_removed_without_touching_the_rest() {
    let own = ".mine { color: red; }";
    let css = with_scrollbar_width(own, Some(12.0));
    assert!(css.starts_with(".mine { color: red; }\n"));
    assert_eq!(scrollbar_width(&css), Some(12.0));
    let changed = with_scrollbar_width(&css, Some(8.0));
    assert_eq!(scrollbar_width(&changed), Some(8.0));
    assert_eq!(changed.matches("luconf").count(), 2);
    assert_eq!(with_scrollbar_width(&changed, None), ".mine { color: red; }\n");
    assert_eq!(scrollbar_width(own), None);
    assert_eq!(with_scrollbar_width("", None), "");
}

#[test]
fn gtk_settings_files_keep_other_keys() {
    let root = std::env::temp_dir().join(format!("luconf-themes-test-{}", std::process::id()));
    let path = root.join("gtk-3.0/settings.ini");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "[Settings]\ngtk-font-name=Cantarell 11\n").unwrap();
    assert!(!read_bool(&path, "gtk-menu-images", false));
    write_bool(&path, "gtk-menu-images", true).unwrap();
    assert!(read_bool(&path, "gtk-menu-images", false));
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    assert!(text.contains("gtk-font-name=Cantarell 11"));
    assert!(read_bool(&root.join("missing.ini"), "gtk-primary-button-warps-slider", true));
}

#[test]
fn themes_are_listed_once_with_their_index_names() {
    let root = std::env::temp_dir().join(format!("luconf-themes-list-{}", std::process::id()));
    let user = root.join("user");
    let system = root.join("system");
    for dir in [user.join("Mine/cursors"), system.join("Mine/cursors"), system.join("Other/cursors"), system.join("Plain"), system.join("default/cursors")] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(system.join("Other/index.theme"), "[Icon Theme]\nName=Other Cursors\n").unwrap();
    let themes = list(&[user.clone(), system.clone()], |dir| dir.join("cursors").is_dir(), "Icon Theme", &["default"]);
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        themes,
        [
            Theme { id: "Mine".into(), name: "Mine".into(), dir: Some(user.join("Mine")) },
            Theme { id: "Other".into(), name: "Other Cursors".into(), dir: Some(system.join("Other")) },
        ]
    );
}

#[test]
fn icon_themes_name_their_example_icon() {
    let root = std::env::temp_dir().join(format!("luconf-themes-example-{}", std::process::id()));
    std::fs::create_dir_all(root.join("Mine")).unwrap();
    std::fs::create_dir_all(root.join("Plain")).unwrap();
    std::fs::write(root.join("Mine/index.theme"), "[Icon Theme]\nName=Mine\nExample= folder-music \n").unwrap();
    std::fs::write(root.join("Plain/index.theme"), "[Icon Theme]\nName=Plain\n").unwrap();
    let theme = |id: &str| Theme { id: id.into(), name: id.into(), dir: Some(root.join(id)) };
    let examples = (example_icon(&theme("Mine")), example_icon(&theme("Plain")));
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(examples, (Some("folder-music".to_string()), None));
    assert_eq!(example_icon(&Theme { id: "Adwaita".into(), name: "Adwaita".into(), dir: None }), None);
}
