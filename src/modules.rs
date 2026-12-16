use gtk4::glib::{self, KeyFile, KeyFileFlags};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

const ENTRY: &str = "Desktop Entry";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    Appearance,
    Preferences,
    Hardware,
    Administration,
}

impl Category {
    pub const ALL: [Category; 4] = [Category::Appearance, Category::Preferences, Category::Hardware, Category::Administration];

    pub fn title(self) -> &'static str {
        match self {
            Category::Appearance => "Appearance",
            Category::Preferences => "Preferences",
            Category::Hardware => "Hardware",
            Category::Administration => "Administration",
        }
    }

    fn from_key(key: &str) -> Option<Category> {
        Category::ALL.into_iter().find(|category| category.title().eq_ignore_ascii_case(key))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub category: Category,
    pub ui: Option<PathBuf>,
}

impl Module {
    pub fn matches(&self, query: &str) -> bool {
        self.name.to_lowercase().contains(&query.trim().to_lowercase())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
    Module(Module),
    Hidden,
}

pub fn module_dirs() -> Vec<PathBuf> {
    std::iter::once(glib::user_data_dir())
        .chain(glib::system_data_dirs())
        .map(|dir| dir.join("lunox").join("conf"))
        .collect()
}

pub fn discover(dirs: &[PathBuf]) -> (Vec<Module>, Vec<String>) {
    let mut seen = HashSet::new();
    let mut modules = Vec::new();
    let mut errors = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for id in entries.flatten().filter_map(|entry| entry.file_name().into_string().ok()) {
            if seen.contains(&id) {
                continue;
            }
            let module_dir = dir.join(&id);
            let file = module_dir.join(format!("{id}.desktop"));
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            seen.insert(id.clone());
            match parse(&id, &module_dir, &text) {
                Ok(Parsed::Module(module)) => modules.push(module),
                Ok(Parsed::Hidden) => {}
                Err(error) => errors.push(format!("{}: {error}", file.display())),
            }
        }
    }
    modules.sort_by_key(|module| (module.category, module.name.to_lowercase()));
    (modules, errors)
}

pub fn parse(id: &str, dir: &Path, text: &str) -> Result<Parsed, String> {
    let file = KeyFile::new();
    file.load_from_data(text, KeyFileFlags::NONE).map_err(|error| error.to_string())?;
    if !file.has_group(ENTRY) {
        return Err(format!("no [{ENTRY}] group"));
    }
    if file.boolean(ENTRY, "Hidden").unwrap_or(false) {
        return Ok(Parsed::Hidden);
    }
    let localized = |key: &str| file.locale_string(ENTRY, key, None).ok().map(|value| value.to_string());
    let name = localized("Name").filter(|name| !name.is_empty()).ok_or("Name is missing")?;
    let category = file
        .string(ENTRY, "X-Lunox-Category")
        .ok()
        .and_then(|key| Category::from_key(&key))
        .ok_or("X-Lunox-Category must be appearance, preferences, hardware or administration")?;
    Ok(Parsed::Module(Module {
        id: id.to_string(),
        name,
        icon: file
            .string(ENTRY, "Icon")
            .map(|icon| icon.to_string())
            .unwrap_or_else(|_| "preferences-system".to_string()),
        category,
        ui: file.string(ENTRY, "X-Lunox-Ui").ok().map(|ui| dir.join(ui.as_str())),
    }))
}

#[cfg(test)]
#[path = "../tests/unit/modules.rs"]
mod tests;
