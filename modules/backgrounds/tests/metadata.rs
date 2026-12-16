use super::{Details, exif_artist, parse_wallpapers, png_text};
use std::path::PathBuf;

fn tiff(little_endian: bool, artist: &str) -> Vec<u8> {
    let u16_bytes = |value: u16| if little_endian { value.to_le_bytes() } else { value.to_be_bytes() };
    let u32_bytes = |value: u32| if little_endian { value.to_le_bytes() } else { value.to_be_bytes() };
    let mut text = artist.as_bytes().to_vec();
    text.push(0);
    let mut bytes = if little_endian { b"II".to_vec() } else { b"MM".to_vec() };
    bytes.extend(u16_bytes(42));
    bytes.extend(u32_bytes(8));
    bytes.extend(u16_bytes(1));
    bytes.extend(u16_bytes(0x013B));
    bytes.extend(u16_bytes(2));
    bytes.extend(u32_bytes(text.len() as u32));
    bytes.extend(u32_bytes(26));
    bytes.extend(u32_bytes(0));
    bytes.extend(text);
    bytes
}

#[test]
fn wallpapers_give_their_name_and_artist_for_light_and_dark_files() {
    let xml = r#"<?xml version="1.0"?>
<wallpapers>
  <wallpaper deleted="false">
    <name xml:lang="de">Blätter</name>
    <name>Leaves &amp; Rain</name>
    <artist>Jane Doe</artist>
    <filename>/usr/share/backgrounds/f41/default/day.png</filename>
    <filename-dark>/usr/share/backgrounds/f41/default/night.png</filename-dark>
    <options>zoom</options>
  </wallpaper>
  <wallpaper>
    <filename>/usr/share/backgrounds/other.jpg</filename>
  </wallpaper>
</wallpapers>"#;
    let leaves = Details { name: Some("Leaves & Rain".into()), artist: Some("Jane Doe".into()) };
    assert_eq!(
        parse_wallpapers(xml),
        [
            (PathBuf::from("/usr/share/backgrounds/f41/default/day.png"), leaves.clone()),
            (PathBuf::from("/usr/share/backgrounds/f41/default/night.png"), leaves),
            (PathBuf::from("/usr/share/backgrounds/other.jpg"), Details::default()),
        ]
    );
}

#[test]
fn the_artist_is_read_from_jpeg_exif_in_either_byte_order() {
    for little_endian in [true, false] {
        let exif = tiff(little_endian, "Jane Doe");
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00, 0xFF, 0xE1];
        jpeg.extend(((exif.len() + 8) as u16).to_be_bytes());
        jpeg.extend(b"Exif\0\0");
        jpeg.extend(exif);
        jpeg.extend([0xFF, 0xDA, 0x00, 0x02]);
        assert_eq!(exif_artist(&jpeg).as_deref(), Some("Jane Doe"));
    }
}

#[test]
fn the_artist_is_read_from_a_png_exif_chunk() {
    let exif = tiff(true, "John");
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend(0u32.to_be_bytes());
    png.extend(b"IDAT");
    png.extend([0; 4]);
    png.extend((exif.len() as u32).to_be_bytes());
    png.extend(b"eXIf");
    png.extend(exif);
    png.extend([0; 4]);
    assert_eq!(exif_artist(&png).as_deref(), Some("John"));
}

#[test]
fn images_without_an_artist_or_broken_ones_give_none() {
    assert_eq!(exif_artist(b"not an image"), None);
    assert_eq!(exif_artist(&[0xFF, 0xD8, 0xFF, 0xE1, 0xFF, 0xFF]), None);
    assert_eq!(exif_artist(&[0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x00]), None);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend(0xFFFF_FFFFu32.to_be_bytes());
    png.extend(b"eXIf");
    assert_eq!(exif_artist(&png), None);
}

#[test]
fn png_text_finds_a_key_and_ignores_other_chunks() {
    let chunk = |kind: &[u8], data: &[u8]| {
        let mut bytes = (data.len() as u32).to_be_bytes().to_vec();
        bytes.extend(kind);
        bytes.extend(data);
        bytes.extend([0; 4]);
        bytes
    };
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend(chunk(b"tEXt", b"Thumb::URI\0file:///a.png"));
    png.extend(chunk(b"zTXt", b"Thumb::MTime\0wrong"));
    png.extend(chunk(b"tEXt", b"Thumb::MTime\01700000000"));
    png.extend(chunk(b"IEND", b""));
    png.extend(chunk(b"tEXt", b"After\0end"));
    assert_eq!(png_text(&png, "Thumb::MTime").as_deref(), Some("1700000000"));
    assert_eq!(png_text(&png, "Thumb::URI").as_deref(), Some("file:///a.png"));
    assert_eq!(png_text(&png, "After"), None);
    assert_eq!(png_text(b"not a png", "Thumb::MTime"), None);
}
