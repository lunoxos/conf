use super::cover_crop;

#[test]
fn every_shape_is_cropped_to_the_tile_shape_around_its_middle() {
    assert_eq!(cover_crop(1920, 1080, 160, 100), (96, 0, 1728, 1080));
    assert_eq!(cover_crop(1080, 1920, 160, 100), (0, 622, 1080, 675));
    assert_eq!(cover_crop(256, 256, 160, 100), (0, 48, 256, 160));
    assert_eq!(cover_crop(160, 100, 160, 100), (0, 0, 160, 100));
    assert_eq!(cover_crop(1, 1, 160, 100), (0, 0, 1, 1));
    assert_eq!(cover_crop(0, 0, 160, 100), (0, 0, 1, 1));
}
