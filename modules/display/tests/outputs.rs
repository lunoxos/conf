use super::{Pending, logical_size, monitor_key, preview};
use wayland_client::protocol::wl_output::Transform;

fn pending(size: (i32, i32), transform: Transform, scale: f64) -> Pending {
    Pending { enabled: true, size: Some(size), refresh: Some(60000), transform, scale }
}

#[test]
fn monitor_keys_match_the_compositor_monitors_file() {
    assert_eq!(monitor_key("DP-1", "Dell Inc.", "U2720Q", "ABC123"), "Dell Inc. / U2720Q / ABC123");
    assert_eq!(monitor_key("eDP-1", "BOE", "0x0BCA", ""), "BOE / 0x0BCA / connector eDP-1");
    assert_eq!(monitor_key("HDMI-A-1", "Some[1]", "Model", "Unknown"), "Some 1  / Model / connector HDMI-A-1");
}

#[test]
fn logical_sizes_follow_rotation_and_scale() {
    assert_eq!(logical_size(&pending((1920, 1080), Transform::Normal, 1.0)), (1920.0, 1080.0));
    assert_eq!(logical_size(&pending((1920, 1080), Transform::_90, 1.0)), (1080.0, 1920.0));
    assert_eq!(logical_size(&pending((3840, 2160), Transform::_180, 2.0)), (1920.0, 1080.0));
    assert_eq!(logical_size(&pending((2560, 1440), Transform::_270, 1.25)), (1152.0, 2048.0));
}

#[test]
fn the_preview_lines_monitors_up_like_the_compositor_and_puts_disabled_ones_last() {
    let rects = preview(&[(true, 1920, (1280.0, 720.0)), (false, 0, (800.0, 600.0)), (true, 0, (1920.0, 1080.0))]);
    assert_eq!(rects, [(1920.0, 0.0, 1280.0, 720.0), (3200.0, 0.0, 800.0, 600.0), (0.0, 0.0, 1920.0, 1080.0)]);
}
