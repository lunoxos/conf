use super::{Mix, can_fade, card_for, has_lfe, mix, parse_cards, parse_devices, peak, volumes_for};

const SINKS: &str = r#"[{"index":48,"name":"alsa_output.pci.analog-surround-51","description":"Built-in Audio Analog Surround 5.1",
"channel_map":"front-left,front-right,rear-left,rear-right,front-center,lfe","mute":false,
"volume":{"front-left":{"value":65536},"front-right":{"value":32768},"rear-left":{"value":32768},"rear-right":{"value":16384},"front-center":{"value":65536},"lfe":{"value":32768}},
"properties":{"device.icon_name":"audio-card-analog-pci","alsa.card":"0"}}]"#;

const SOURCES: &str = r#"[
{"name":"alsa_output.pci.analog-stereo.monitor","monitor_of_sink":"alsa_output.pci.analog-stereo","channel_map":"front-left,front-right","volume":{},"properties":{"device.class":"monitor"}},
{"name":"alsa_input.pci.analog-stereo","description":"Built-in Audio Analog Stereo","monitor_of_sink":null,"channel_map":"mono","mute":true,"volume":{"mono":{"value":65536}},"properties":{}}]"#;

const CARDS: &str = r#"[{"name":"alsa_card.pci","active_profile":"output:analog-stereo","properties":{"alsa.card":"0"},
"profiles":{"off":{"description":"Off","priority":0,"available":true},
"output:analog-stereo":{"description":"Analog Stereo Output","priority":6500,"available":true},
"output:hdmi-stereo":{"description":"Digital Stereo (HDMI) Output","priority":5900,"available":false}}}]"#;

fn channels(map: &str) -> Vec<String> {
    map.split(',').map(str::to_string).collect()
}

#[test]
fn devices_come_from_pactl_json_without_monitors() {
    let sinks = parse_devices(SINKS, "audio-card");
    assert_eq!(sinks.len(), 1);
    assert_eq!(sinks[0].icon, "audio-card-analog-pci");
    assert_eq!(sinks[0].channels.len(), 6);
    assert_eq!(sinks[0].volumes[1], 32768.0);
    let sources = parse_devices(SOURCES, "audio-input-microphone");
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].icon, "audio-input-microphone");
    assert!(sources[0].mute);
}

#[test]
fn a_card_lists_its_available_profiles_by_priority() {
    let cards = parse_cards(CARDS);
    let names: Vec<&str> = cards[0].profiles.iter().map(|profile| profile.name.as_str()).collect();
    assert_eq!(names, ["output:analog-stereo", "off"]);
    let sink = &parse_devices(SINKS, "audio-card")[0];
    assert_eq!(card_for(sink, &cards).map(|card| card.name.as_str()), Some("alsa_card.pci"));
}

#[test]
fn fade_and_subwoofer_need_rear_and_lfe_channels() {
    assert!(can_fade(&channels("front-left,front-right,rear-left,rear-right")));
    assert!(!can_fade(&channels("front-left,front-right")));
    assert!(has_lfe(&channels("front-left,front-right,lfe")));
    assert!(!has_lfe(&channels("mono")));
}

#[test]
fn channel_volumes_turn_into_volume_balance_fade_and_subwoofer_and_back() {
    let map = channels("front-left,front-right,rear-left,rear-right,lfe");
    let wanted = Mix { volume: 0.8, balance: 0.5, fade: -0.25, lfe: 0.5 };
    let volumes = volumes_for(&map, wanted);
    assert_eq!(volumes, [19661.0, 39322.0, 26214.0, 52429.0, 26214.0]);
    let back = mix(&map, &[32768.0, 65536.0, 32768.0, 65536.0, 32768.0]);
    assert_eq!(back, Mix { volume: 1.0, balance: 0.5, fade: 0.0, lfe: 0.5 });
}

#[test]
fn the_input_level_is_the_loudest_sample() {
    let samples: Vec<u8> = [0_i16, -16384, 8192].iter().flat_map(|sample| sample.to_le_bytes()).collect();
    assert_eq!(peak(&samples), 0.5);
}
