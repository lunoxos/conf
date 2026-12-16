use gtk4::gio;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

pub fn subfolders(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    found.sort();
    found
}

pub fn images_in(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(folder) = pending.pop() {
        let Ok(real) = folder.canonicalize() else {
            continue;
        };
        if !seen.insert(real) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            if path.is_dir() {
                pending.push(path);
            } else if path.is_file() && is_image(&path) {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

fn is_image(path: &Path) -> bool {
    gio::content_type_guess(Some(path), None).0.starts_with("image/")
}

#[cfg(test)]
#[path = "../tests/scan.rs"]
mod tests;
