use gtk4::{
    Adjustment, Builder, Button, DropDown, FlowBox, FlowBoxChild, Image, Label, LevelBar, ListBoxRow, Stack, StringList,
    ToggleButton, glib, prelude::*,
};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    io::Read,
    process::{Child, Command, Stdio},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

const NORM: f64 = 65536.0;
const REFRESH: Duration = Duration::from_secs(2);
const METER: Duration = Duration::from_millis(50);
const TEST_SOUND: &str = "/usr/share/sounds/freedesktop/stereo/audio-test-signal.oga";
const DEVICE_UI: &str = include_str!("device.ui");

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub name: String,
    pub description: String,
    pub icon: String,
    pub channels: Vec<String>,
    pub volumes: Vec<f64>,
    pub mute: bool,
    pub device_name: Option<String>,
    pub alsa_card: Option<String>,
    pub device_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    pub name: String,
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub name: String,
    pub profiles: Vec<Profile>,
    pub active: String,
    pub alsa_card: Option<String>,
    pub object_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mix {
    pub volume: f64,
    pub balance: f64,
    pub fade: f64,
    pub lfe: f64,
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_string)
}

pub fn parse_devices(json: &str, fallback_icon: &str) -> Vec<Device> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    items
        .iter()
        .filter(|item| {
            let monitor_of = item.get("monitor_of_sink").and_then(Value::as_str).unwrap_or("");
            let class = item.pointer("/properties/device.class").and_then(Value::as_str).unwrap_or("");
            (monitor_of.is_empty() || monitor_of == "n/a") && class != "monitor"
        })
        .filter_map(|item| {
            let properties = item.get("properties").cloned().unwrap_or(Value::Null);
            let channels: Vec<String> = item
                .get("channel_map")
                .and_then(Value::as_str)
                .unwrap_or("")
                .split(',')
                .filter(|channel| !channel.is_empty())
                .map(str::to_string)
                .collect();
            let volumes = channels
                .iter()
                .map(|channel| item.pointer(&format!("/volume/{channel}/value")).and_then(Value::as_f64).unwrap_or(0.0))
                .collect();
            Some(Device {
                name: text(item, "name")?,
                description: text(item, "description").unwrap_or_default(),
                icon: text(&properties, "device.icon_name").unwrap_or_else(|| fallback_icon.to_string()),
                channels,
                volumes,
                mute: item.get("mute").and_then(Value::as_bool).unwrap_or(false),
                device_name: text(&properties, "device.name"),
                alsa_card: text(&properties, "alsa.card"),
                device_id: text(&properties, "device.id"),
            })
        })
        .collect()
}

pub fn parse_cards(json: &str) -> Vec<Card> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let properties = item.get("properties").cloned().unwrap_or(Value::Null);
            let mut profiles: Vec<(i64, Profile)> = item
                .get("profiles")
                .and_then(Value::as_object)
                .map(|profiles| {
                    profiles
                        .iter()
                        .filter(|(_, profile)| profile.get("available").and_then(Value::as_bool).unwrap_or(true))
                        .map(|(name, profile)| {
                            let priority = profile.get("priority").and_then(Value::as_i64).unwrap_or(0);
                            let description = text(profile, "description").unwrap_or_else(|| name.clone());
                            (priority, Profile { name: name.clone(), description })
                        })
                        .collect()
                })
                .unwrap_or_default();
            profiles.sort_by(|a, b| b.0.cmp(&a.0));
            Some(Card {
                name: text(item, "name")?,
                profiles: profiles.into_iter().map(|(_, profile)| profile).collect(),
                active: text(item, "active_profile").unwrap_or_default(),
                alsa_card: text(&properties, "alsa.card"),
                object_id: text(&properties, "object.id"),
            })
        })
        .collect()
}

pub fn card_for<'a>(device: &Device, cards: &'a [Card]) -> Option<&'a Card> {
    let same = |a: &Option<String>, b: &Option<String>| a.is_some() && a == b;
    cards.iter().find(|card| {
        device.device_name.as_deref() == Some(card.name.as_str())
            || same(&device.alsa_card, &card.alsa_card)
            || same(&device.device_id, &card.object_id)
    })
}

fn is_lfe(channel: &str) -> bool {
    channel == "lfe"
}

fn is_left(channel: &str) -> bool {
    channel.contains("left")
}

fn is_right(channel: &str) -> bool {
    channel.contains("right")
}

fn is_rear(channel: &str) -> bool {
    channel.contains("rear")
}

fn is_front(channel: &str) -> bool {
    channel.starts_with("front") || channel.starts_with("top-front")
}

pub fn can_fade(channels: &[String]) -> bool {
    channels.iter().any(|channel| is_front(channel)) && channels.iter().any(|channel| is_rear(channel))
}

pub fn has_lfe(channels: &[String]) -> bool {
    channels.iter().any(|channel| is_lfe(channel))
}

fn ratio(low: Option<f64>, high: Option<f64>) -> f64 {
    match (low, high) {
        (Some(low), Some(high)) if low > high && low > 0.0 => -1.0 + high / low,
        (Some(low), Some(high)) if high > low && high > 0.0 => 1.0 - low / high,
        _ => 0.0,
    }
}

pub fn mix(channels: &[String], volumes: &[f64]) -> Mix {
    let average = |wanted: fn(&str) -> bool| {
        let picked: Vec<f64> = channels
            .iter()
            .zip(volumes)
            .filter(|(channel, _)| wanted(channel))
            .map(|(_, volume)| *volume)
            .collect();
        (!picked.is_empty()).then(|| picked.iter().sum::<f64>() / picked.len() as f64)
    };
    let loudest = channels
        .iter()
        .zip(volumes)
        .filter(|(channel, _)| !is_lfe(channel))
        .map(|(_, volume)| *volume)
        .fold(0.0, f64::max);
    let lfe = channels
        .iter()
        .zip(volumes)
        .find(|(channel, _)| is_lfe(channel))
        .map(|(_, volume)| if loudest > 0.0 { (volume / loudest).clamp(0.0, 1.0) } else { 1.0 })
        .unwrap_or(1.0);
    Mix {
        volume: loudest / NORM,
        balance: ratio(average(is_left), average(is_right)),
        fade: ratio(average(is_rear), average(is_front)),
        lfe,
    }
}

pub fn volumes_for(channels: &[String], mix: Mix) -> Vec<f64> {
    channels
        .iter()
        .map(|channel| {
            let mut volume = mix.volume;
            if is_lfe(channel) {
                volume *= mix.lfe;
            } else {
                if is_left(channel) && mix.balance > 0.0 {
                    volume *= 1.0 - mix.balance;
                }
                if is_right(channel) && mix.balance < 0.0 {
                    volume *= 1.0 + mix.balance;
                }
                if is_rear(channel) && mix.fade > 0.0 {
                    volume *= 1.0 - mix.fade;
                }
                if is_front(channel) && mix.fade < 0.0 {
                    volume *= 1.0 + mix.fade;
                }
            }
            (volume * NORM).round()
        })
        .collect()
}

pub fn peak(samples: &[u8]) -> f32 {
    samples
        .chunks_exact(2)
        .map(|pair| (i16::from_le_bytes([pair[0], pair[1]]) as f32).abs() / 32768.0)
        .fold(0.0, f32::max)
}

fn pactl(args: &[&str]) -> Option<String> {
    let output = Command::new("pactl").args(args).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

struct Side {
    grid: FlowBox,
    level: Adjustment,
    mute: ToggleButton,
    scale: gtk4::Scale,
    devices: RefCell<Vec<Device>>,
    default: RefCell<Option<Device>>,
    sink: bool,
}

struct Meter {
    child: Child,
    source: String,
}

struct Page {
    root: Stack,
    output: Side,
    input: Side,
    balance: Adjustment,
    fade: Adjustment,
    subwoofer: Adjustment,
    fade_row: ListBoxRow,
    subwoofer_row: ListBoxRow,
    profile_row: ListBoxRow,
    profile: DropDown,
    profiles: StringList,
    card: RefCell<Option<Card>>,
    meter_bar: LevelBar,
    meter: RefCell<Option<Meter>>,
    peak: Arc<AtomicU32>,
    updating: Cell<bool>,
}

impl Page {
    fn quietly(&self, change: impl FnOnce()) {
        self.updating.set(true);
        change();
        self.updating.set(false);
    }

    fn show_grid(&self, side: &Side, devices: Vec<Device>, default: Option<String>) {
        let same = side.devices.borrow().iter().map(|device| (&device.name, &device.description)).eq(devices
            .iter()
            .map(|device| (&device.name, &device.description)));
        self.quietly(|| {
            if !same {
                while let Some(child) = side.grid.child_at_index(0) {
                    side.grid.remove(&child);
                }
                for device in &devices {
                    let builder = Builder::from_string(DEVICE_UI);
                    let (Some(tile), Some(icon), Some(name)) = (
                        builder.object::<FlowBoxChild>("device"),
                        builder.object::<Image>("icon"),
                        builder.object::<Label>("name"),
                    ) else {
                        continue;
                    };
                    icon.set_from_gicon(&gtk4::gio::ThemedIcon::with_default_fallbacks(&device.icon));
                    name.set_label(&device.description);
                    side.grid.append(&tile);
                }
            }
            let chosen = devices
                .iter()
                .position(|device| Some(&device.name) == default.as_ref())
                .and_then(|index| side.grid.child_at_index(index as i32));
            match chosen {
                Some(child) => side.grid.select_child(&child),
                None => side.grid.unselect_all(),
            }
        });
        *side.default.borrow_mut() = devices.iter().find(|device| Some(&device.name) == default.as_ref()).cloned();
        *side.devices.borrow_mut() = devices;
    }

    fn show_levels(&self, side: &Side) {
        let device = side.default.borrow().clone();
        let mix = device.as_ref().map(|device| mix(&device.channels, &device.volumes));
        let muted = device.as_ref().is_some_and(|device| device.mute);
        self.quietly(|| {
            side.level.set_value((mix.map_or(0.0, |mix| mix.volume) * 100.0).round().min(100.0));
            side.mute.set_active(muted);
            side.scale.set_sensitive(device.is_some() && !muted);
            if side.sink {
                let channels = device.as_ref().map(|device| device.channels.clone()).unwrap_or_default();
                let mix = mix.unwrap_or(Mix { volume: 0.0, balance: 0.0, fade: 0.0, lfe: 1.0 });
                self.balance.set_value((mix.balance * 100.0).round());
                self.fade.set_value((mix.fade * 100.0).round());
                self.subwoofer.set_value((mix.lfe * 100.0).round());
                self.fade_row.set_sensitive(can_fade(&channels));
                self.subwoofer_row.set_sensitive(has_lfe(&channels));
            }
        });
    }

    fn show_profiles(&self, cards: &[Card]) {
        let card = self.output.default.borrow().as_ref().and_then(|device| card_for(device, cards)).cloned();
        self.quietly(|| {
            let names: Vec<&str> = card
                .as_ref()
                .map(|card| card.profiles.iter().map(|profile| profile.description.as_str()).collect())
                .unwrap_or_default();
            let old: Vec<String> = (0..self.profiles.n_items()).filter_map(|index| self.profiles.string(index).map(|text| text.to_string())).collect();
            if old.iter().map(String::as_str).ne(names.iter().copied()) {
                self.profiles.splice(0, self.profiles.n_items(), &names);
            }
            let active = card
                .as_ref()
                .and_then(|card| card.profiles.iter().position(|profile| profile.name == card.active));
            self.profile.set_selected(active.map_or(gtk4::INVALID_LIST_POSITION, |index| index as u32));
            self.profile_row.set_sensitive(card.is_some());
        });
        *self.card.borrow_mut() = card;
    }

    fn refresh(&self) {
        let sinks = pactl(&["-f", "json", "list", "sinks"]).map(|json| parse_devices(&json, "audio-card")).unwrap_or_default();
        let sources = pactl(&["-f", "json", "list", "sources"])
            .map(|json| parse_devices(&json, "audio-input-microphone"))
            .unwrap_or_default();
        let cards = pactl(&["-f", "json", "list", "cards"]).map(|json| parse_cards(&json)).unwrap_or_default();
        self.show_grid(&self.output, sinks, pactl(&["get-default-sink"]));
        self.show_grid(&self.input, sources, pactl(&["get-default-source"]));
        self.show_levels(&self.output);
        self.show_levels(&self.input);
        self.show_profiles(&cards);
        self.follow_meter();
    }

    fn choose(&self, side: &Side) {
        let index = side.grid.selected_children().first().map(|child| child.index());
        let device = index.and_then(|index| side.devices.borrow().get(index as usize).cloned());
        let current = side.default.borrow().as_ref().map(|known| known.name.clone());
        if let Some(device) = device
            && current.as_ref() != Some(&device.name)
        {
            pactl(&[if side.sink { "set-default-sink" } else { "set-default-source" }, &device.name]);
            self.refresh();
        }
    }

    fn set_output(&self) {
        let Some(device) = self.output.default.borrow().clone() else {
            return;
        };
        let wanted = Mix {
            volume: self.output.level.value() / 100.0,
            balance: self.balance.value() / 100.0,
            fade: if can_fade(&device.channels) { self.fade.value() / 100.0 } else { 0.0 },
            lfe: if has_lfe(&device.channels) { self.subwoofer.value() / 100.0 } else { 1.0 },
        };
        let volumes: Vec<String> = volumes_for(&device.channels, wanted).iter().map(|volume| volume.to_string()).collect();
        let mut args = vec!["set-sink-volume", device.name.as_str()];
        args.extend(volumes.iter().map(String::as_str));
        pactl(&args);
    }

    fn set_input(&self) {
        if let Some(device) = self.input.default.borrow().as_ref() {
            let level = format!("{}%", self.input.level.value().round());
            pactl(&["set-source-volume", &device.name, &level]);
        }
    }

    fn set_mute(&self, side: &Side) {
        if let Some(device) = side.default.borrow().as_ref() {
            let wanted = if side.mute.is_active() { "1" } else { "0" };
            pactl(&[if side.sink { "set-sink-mute" } else { "set-source-mute" }, &device.name, wanted]);
        }
        side.scale.set_sensitive(side.default.borrow().is_some() && !side.mute.is_active());
    }

    fn set_profile(&self) {
        let card = self.card.borrow().clone();
        let selected = self.profile.selected();
        if let Some(card) = card
            && let Some(profile) = card.profiles.get(selected as usize)
            && profile.name != card.active
        {
            pactl(&["set-card-profile", &card.name, &profile.name]);
            self.refresh();
        }
    }

    fn test_sound(&self) {
        if let Some(device) = self.output.default.borrow().as_ref()
            && std::path::Path::new(TEST_SOUND).is_file()
        {
            let _ = Command::new("paplay").args(["-d", &device.name, TEST_SOUND]).spawn();
        }
    }

    fn stop_meter(&self) {
        if let Some(mut meter) = self.meter.borrow_mut().take() {
            let _ = meter.child.kill();
            let _ = meter.child.wait();
        }
        self.peak.store(0, Ordering::Relaxed);
        self.meter_bar.set_value(0.0);
    }

    fn follow_meter(&self) {
        let showing = self.root.root().is_some() && self.root.visible_child_name().is_some_and(|name| name == "input");
        let source = self.input.default.borrow().as_ref().map(|device| device.name.clone());
        let running = self.meter.borrow().as_ref().map(|meter| meter.source.clone());
        let wanted = source.filter(|_| showing);
        if wanted == running {
            return;
        }
        self.stop_meter();
        let Some(source) = wanted else {
            return;
        };
        let spawned = Command::new("parec")
            .args(["-d", &source, "--raw", "--format=s16le", "--channels=1", "--rate=16000", "--latency-msec=30"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = spawned else {
            return;
        };
        if let Some(mut stdout) = child.stdout.take() {
            let shared = self.peak.clone();
            std::thread::spawn(move || {
                let mut chunk = [0_u8; 960];
                while let Ok(read) = stdout.read(&mut chunk) {
                    if read == 0 {
                        break;
                    }
                    let level = peak(&chunk[..read]);
                    let shown = f32::from_bits(shared.load(Ordering::Relaxed));
                    shared.store(level.max(shown).to_bits(), Ordering::Relaxed);
                }
            });
        }
        *self.meter.borrow_mut() = Some(Meter { child, source });
    }

    fn tick_meter(&self) {
        let level = f32::from_bits(self.peak.swap(0, Ordering::Relaxed));
        let muted = self.input.mute.is_active();
        self.meter_bar.set_value(if muted { 0.0 } else { f64::from(level).clamp(0.0, 1.0) });
    }
}

pub fn setup(builder: &Builder) {
    let side = |grid: &str, level: &str, mute: &str, scale: &str, sink: bool| {
        Some(Side {
            grid: builder.object(grid)?,
            level: builder.object(level)?,
            mute: builder.object(mute)?,
            scale: builder.object(scale)?,
            devices: RefCell::default(),
            default: RefCell::default(),
            sink,
        })
    };
    let page = (|| {
        Some(Page {
            root: builder.object("root")?,
            output: side("output-devices", "output-level", "output-mute", "output-volume", true)?,
            input: side("input-devices", "input-level", "input-mute", "input-volume", false)?,
            balance: builder.object("balance-level")?,
            fade: builder.object("fade-level")?,
            subwoofer: builder.object("subwoofer-level")?,
            fade_row: builder.object("fade-row")?,
            subwoofer_row: builder.object("subwoofer-row")?,
            profile_row: builder.object("profile-row")?,
            profile: builder.object("profile")?,
            profiles: builder.object("profiles")?,
            card: RefCell::default(),
            meter_bar: builder.object("input-meter")?,
            meter: RefCell::default(),
            peak: Arc::default(),
            updating: Cell::new(false),
        })
    })();
    let Some(page) = page.map(Rc::new) else {
        return;
    };
    page.refresh();

    for sink in [true, false] {
        let side = if sink { &page.output } else { &page.input };
        let watched = page.clone();
        side.grid.connect_selected_children_changed(move |_| {
            if !watched.updating.get() {
                watched.choose(if sink { &watched.output } else { &watched.input });
            }
        });
        let watched = page.clone();
        side.level.connect_value_changed(move |_| {
            if watched.updating.get() {
                return;
            }
            if sink { watched.set_output() } else { watched.set_input() }
        });
        let watched = page.clone();
        side.mute.connect_toggled(move |_| {
            if !watched.updating.get() {
                watched.set_mute(if sink { &watched.output } else { &watched.input });
            }
        });
    }
    for adjustment in [&page.balance, &page.fade, &page.subwoofer] {
        let watched = page.clone();
        adjustment.connect_value_changed(move |_| {
            if !watched.updating.get() {
                watched.set_output();
            }
        });
    }
    {
        let watched = page.clone();
        page.profile.connect_selected_notify(move |_| {
            if !watched.updating.get() {
                watched.set_profile();
            }
        });
    }
    if let Some(test) = builder.object::<Button>("test-sound") {
        let watched = page.clone();
        test.connect_clicked(move |_| watched.test_sound());
    }
    {
        let watched = page.clone();
        page.root.connect_visible_child_name_notify(move |_| watched.follow_meter());
    }
    {
        let watched = page.clone();
        glib::timeout_add_local(METER, move || {
            if watched.root.root().is_none() {
                watched.stop_meter();
                return glib::ControlFlow::Break;
            }
            watched.tick_meter();
            glib::ControlFlow::Continue
        });
    }
    glib::timeout_add_local(REFRESH, move || {
        if page.root.root().is_none() {
            return glib::ControlFlow::Break;
        }
        page.refresh();
        glib::ControlFlow::Continue
    });
}

#[cfg(test)]
#[path = "../tests/lib.rs"]
mod tests;
