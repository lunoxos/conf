use crate::metadata;
use gtk4::{gdk, gdk_pixbuf::{InterpType, Pixbuf}, glib};
use std::{
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
};

pub const WIDTH: i32 = 160;
pub const HEIGHT: i32 = 100;
const SIZE: i32 = 256;

fn thumbnail_path(image: &Path) -> Option<PathBuf> {
    let uri = glib::filename_to_uri(image, None).ok()?;
    let name = glib::compute_checksum_for_string(glib::ChecksumType::Md5, uri.as_str())?;
    Some(glib::user_cache_dir().join("thumbnails").join("large").join(format!("{name}.png")))
}

fn modified(image: &Path) -> Option<String> {
    let time = std::fs::metadata(image).ok()?.modified().ok()?;
    Some(time.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs().to_string())
}

pub fn cached(image: &Path) -> Option<PathBuf> {
    let thumbnail = thumbnail_path(image)?;
    let bytes = std::fs::read(&thumbnail).ok()?;
    (metadata::png_text(&bytes, "Thumb::MTime")? == modified(image)?).then_some(thumbnail)
}

pub fn make(image: &Path) -> Option<PathBuf> {
    let thumbnail = thumbnail_path(image)?;
    let uri = glib::filename_to_uri(image, None).ok()?;
    let modified = modified(image)?;
    let scaled = Pixbuf::from_file_at_scale(image, SIZE, SIZE, true).ok()?;
    let pixbuf = scaled.apply_embedded_orientation().unwrap_or(scaled);
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(thumbnail.parent()?)
        .ok()?;
    let partial = thumbnail.with_extension("part");
    pixbuf
        .savev(&partial, "png", &[("tEXt::Thumb::URI", uri.as_str()), ("tEXt::Thumb::MTime", modified.as_str())])
        .ok()?;
    std::fs::set_permissions(&partial, std::fs::Permissions::from_mode(0o600)).ok()?;
    std::fs::rename(&partial, &thumbnail).ok()?;
    Some(thumbnail)
}

pub fn tile(thumbnail: &Path) -> Option<gdk::Texture> {
    let pixbuf = Pixbuf::from_file(thumbnail).ok()?;
    let (x, y, width, height) = cover_crop(pixbuf.width(), pixbuf.height(), WIDTH, HEIGHT);
    let tile = pixbuf.new_subpixbuf(x, y, width, height).scale_simple(WIDTH, HEIGHT, InterpType::Bilinear)?;
    Some(gdk::Texture::for_pixbuf(&tile))
}

pub fn cover_crop(width: i32, height: i32, aspect_width: i32, aspect_height: i32) -> (i32, i32, i32, i32) {
    let (width, height) = (width.max(1), height.max(1));
    if i64::from(width) * i64::from(aspect_height) > i64::from(height) * i64::from(aspect_width) {
        let cropped = (i64::from(height) * i64::from(aspect_width) / i64::from(aspect_height)).max(1) as i32;
        ((width - cropped) / 2, 0, cropped, height)
    } else {
        let cropped = (i64::from(width) * i64::from(aspect_height) / i64::from(aspect_width)).max(1) as i32;
        (0, (height - cropped) / 2, width, cropped)
    }
}

#[cfg(test)]
#[path = "../tests/thumbnail.rs"]
mod tests;
