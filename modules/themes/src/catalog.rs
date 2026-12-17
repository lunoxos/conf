use gtk4::glib::{self, KeyFile, KeyFileFlags};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

const BUILT_IN_GTK_THEMES: [&str; 4] = ["Adwaita", "Adwaita-dark", "HighContrast", "HighContrastInverse"];
const CSS_START: &str = "/* luconf: scrollbar width */";
const CSS_END: &str = "/* luconf: end */";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub dir: Option<PathBuf>,
}

fn search_dirs(folder: &str) -> Vec<PathBuf> {
    let mut dirs = vec![glib::home_dir().join(format!(".{folder}")), glib::user_data_dir().join(folder)];
    dirs.extend(glib::system_data_dirs().into_iter().map(|dir| dir.join(folder)));
    dirs
}

fn index_name(dir: &Path, group: &str) -> Option<String> {
    let file = KeyFile::new();
    file.load_from_file(dir.join("index.theme"), KeyFileFlags::NONE).ok()?;
    file.locale_string(group, "Name", None).ok().map(|name| name.to_string()).filter(|name| !name.is_empty())
}

pub fn list(dirs: &[PathBuf], accept: impl Fn(&Path) -> bool, group: &str, skip: &[&str]) -> Vec<Theme> {
    let mut seen = HashSet::new();
    let mut themes = Vec::new();
    for root in dirs {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        let mut found: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).filter(|path| path.is_dir()).collect();
        found.sort();
        for dir in found {
            let Some(id) = dir.file_name().and_then(|name| name.to_str()).map(str::to_owned) else {
                continue;
            };
            if skip.contains(&id.as_str()) || !accept(&dir) || !seen.insert(id.clone()) {
                continue;
            }
            let name = index_name(&dir, group).unwrap_or_else(|| id.clone());
            themes.push(Theme { id, name, dir: Some(dir) });
        }
    }
    themes
}

fn sorted(mut themes: Vec<Theme>) -> Vec<Theme> {
    themes.sort_by_key(|theme| theme.name.to_lowercase());
    themes
}

pub fn gtk_themes() -> Vec<Theme> {
    let mut themes = list(
        &search_dirs("themes"),
        |dir| dir.join("gtk-3.0").is_dir() || dir.join("gtk-4.0").is_dir(),
        "Desktop Entry",
        &[],
    );
    for id in BUILT_IN_GTK_THEMES {
        if !themes.iter().any(|theme| theme.id == id) {
            themes.push(Theme { id: id.to_string(), name: id.to_string(), dir: None });
        }
    }
    sorted(themes)
}

pub fn icon_themes() -> Vec<Theme> {
    let has_icons = |dir: &Path| {
        let file = KeyFile::new();
        file.load_from_file(dir.join("index.theme"), KeyFileFlags::NONE).is_ok()
            && file.string("Icon Theme", "Directories").is_ok_and(|directories| !directories.is_empty())
    };
    sorted(list(&search_dirs("icons"), has_icons, "Icon Theme", &["hicolor", "default"]))
}

pub fn cursor_themes() -> Vec<Theme> {
    sorted(list(&search_dirs("icons"), |dir| dir.join("cursors").is_dir(), "Icon Theme", &["default"]))
}

pub fn example_icon(theme: &Theme) -> Option<String> {
    let file = KeyFile::new();
    file.load_from_file(theme.dir.as_ref()?.join("index.theme"), KeyFileFlags::NONE).ok()?;
    file.string("Icon Theme", "Example").ok().map(|name| name.trim().to_string()).filter(|name| !name.is_empty())
}

pub fn thumbnail(theme: &Theme) -> Option<PathBuf> {
    let dir = theme.dir.as_ref()?;
    ["gtk-4.0", "gtk-3.0"].iter().map(|version| dir.join(version).join("thumbnail.png")).find(|path| path.is_file())
}

pub fn cursor_file(theme: &Theme, names: &[&str]) -> Option<PathBuf> {
    let dir = theme.dir.as_ref()?.join("cursors");
    names.iter().map(|name| dir.join(name)).find(|path| path.exists())
}

pub fn xcursor_image(bytes: &[u8], wanted: u32) -> Option<(u32, u32, Vec<u8>)> {
    let u32_at = |at: usize| -> Option<u32> { Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?)) };
    if bytes.get(..4)? != b"Xcur" {
        return None;
    }
    let header = u32_at(4)? as usize;
    let count = u32_at(12)? as usize;
    let position = (0..count.min(4096))
        .filter_map(|index| {
            let entry = header + index * 12;
            (u32_at(entry)? == 0xfffd_0002).then_some((u32_at(entry + 4)?, u32_at(entry + 8)? as usize))
        })
        .min_by_key(|(size, _)| size.abs_diff(wanted))?
        .1;
    let width = u32_at(position + 16)?;
    let height = u32_at(position + 20)?;
    let start = position + u32_at(position)? as usize;
    let length = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    Some((width, height, bytes.get(start..start.checked_add(length)?)?.to_vec()))
}

pub fn read_bool(path: &Path, key: &str, default: bool) -> bool {
    let file = KeyFile::new();
    if file.load_from_file(path, KeyFileFlags::KEEP_COMMENTS).is_err() {
        return default;
    }
    file.boolean("Settings", key).unwrap_or(default)
}

pub fn write_bool(path: &Path, key: &str, value: bool) -> Result<(), String> {
    let file = KeyFile::new();
    let _ = file.load_from_file(path, KeyFileFlags::KEEP_COMMENTS);
    file.set_boolean("Settings", key, value);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    }
    file.save_to_file(path).map_err(|error| error.to_string())
}

fn without_block(css: &str) -> String {
    let Some(start) = css.find(CSS_START) else {
        return css.to_string();
    };
    let end = css[start..].find(CSS_END).map_or(css.len(), |end| start + end + CSS_END.len());
    format!("{}{}", &css[..start], css[end..].trim_start_matches('\n'))
}

pub fn scrollbar_width(css: &str) -> Option<f64> {
    let start = css.find(CSS_START)?;
    let block = &css[start..];
    let value = block.split("min-width:").nth(1)?.split("px").next()?;
    value.trim().parse().ok()
}

pub fn with_scrollbar_width(css: &str, width: Option<f64>) -> String {
    let rest = without_block(css);
    let Some(width) = width else {
        return rest;
    };
    let separator = if rest.is_empty() || rest.ends_with('\n') { "" } else { "\n" };
    format!(
        "{rest}{separator}{CSS_START}\nscrollbar.vertical slider {{ min-width: {width}px; }}\nscrollbar.horizontal slider {{ min-height: {width}px; }}\n{CSS_END}\n"
    )
}

#[cfg(test)]
#[path = "../tests/catalog.rs"]
mod tests;
