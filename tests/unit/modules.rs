use super::{Category, Module, Parsed, discover, parse};
use std::path::{Path, PathBuf};

fn module(id: &str, text: &str) -> Module {
    match parse(id, Path::new("/conf").join(id).as_path(), text) {
        Ok(Parsed::Module(module)) => module,
        other => panic!("{id} did not parse as a module: {other:?}"),
    }
}

#[test]
fn a_module_reads_its_name_icon_category_and_page() {
    let themes = module(
        "themes",
        "[Desktop Entry]\nName=Themes\nIcon=preferences-desktop-theme\nX-Lunox-Category=appearance\nX-Lunox-Ui=themes.ui\n",
    );
    assert_eq!(themes.id, "themes");
    assert_eq!(themes.name, "Themes");
    assert_eq!(themes.icon, "preferences-desktop-theme");
    assert_eq!(themes.category, Category::Appearance);
    assert_eq!(themes.ui, Some(PathBuf::from("/conf/themes/themes.ui")));
}

#[test]
fn hidden_modules_are_skipped_and_broken_ones_are_errors() {
    assert_eq!(parse("x", Path::new("/x"), "[Desktop Entry]\nHidden=true\n"), Ok(Parsed::Hidden));
    assert!(parse("x", Path::new("/x"), "[Desktop Entry]\nName=X\n").is_err());
    assert!(parse("x", Path::new("/x"), "[Desktop Entry]\nName=X\nX-Lunox-Category=kitchen\n").is_err());
    assert!(parse("x", Path::new("/x"), "[Desktop Entry]\nX-Lunox-Category=hardware\n").is_err());
    assert!(parse("x", Path::new("/x"), "Name=X\n").is_err());
}

#[test]
fn search_matches_the_name_ignoring_case() {
    let display = module("display", "[Desktop Entry]\nName=Display\nX-Lunox-Category=hardware\n");
    assert!(display.matches(""));
    assert!(display.matches("  DISP "));
    assert!(!display.matches("bluetooth"));
}

#[test]
fn the_first_folder_wins_and_modules_are_sorted_by_category_then_name() {
    let root = std::env::temp_dir().join(format!("luconf-test-{}", std::process::id()));
    let write = |dir: &Path, id: &str, text: &str| {
        std::fs::create_dir_all(dir.join(id)).unwrap();
        std::fs::write(dir.join(id).join(format!("{id}.desktop")), text).unwrap();
    };
    let user = root.join("user");
    let system = root.join("system");
    write(&user, "users", "[Desktop Entry]\nName=My Users\nX-Lunox-Category=administration\n");
    write(&user, "audio", "[Desktop Entry]\nHidden=true\n");
    write(&system, "users", "[Desktop Entry]\nName=Users\nX-Lunox-Category=administration\n");
    write(&system, "audio", "[Desktop Entry]\nName=Audio\nX-Lunox-Category=hardware\n");
    write(&system, "zoom", "[Desktop Entry]\nName=Zoom\nX-Lunox-Category=appearance\n");
    write(&system, "art", "[Desktop Entry]\nName=art\nX-Lunox-Category=appearance\n");
    write(&system, "broken", "[Desktop Entry]\nName=Broken\n");
    let (modules, errors) = discover(&[user, system, root.join("missing")]);
    std::fs::remove_dir_all(&root).unwrap();
    let names: Vec<&str> = modules.iter().map(|module| module.name.as_str()).collect();
    assert_eq!(names, ["art", "Zoom", "My Users"]);
    assert_eq!(errors.len(), 1);
}

#[test]
fn every_module_in_the_repository_parses_into_its_category() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("modules");
    let (modules, errors) = discover(&[dir]);
    assert!(errors.is_empty(), "{errors:?}");
    for module in &modules {
        if let Some(ui) = &module.ui {
            assert!(ui.is_file(), "{} names a missing {}", module.id, ui.display());
        }
    }
    let count = |category| modules.iter().filter(|module| module.category == category).count();
    assert_eq!(count(Category::Appearance), 4);
    assert_eq!(count(Category::Preferences), 14);
    assert_eq!(count(Category::Hardware), 13);
    assert_eq!(count(Category::Administration), 7);
}
