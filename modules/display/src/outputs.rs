use std::os::fd::{AsRawFd, RawFd};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
    backend::WaylandError,
    event_created_child,
    protocol::{wl_output::Transform, wl_registry},
};
use wayland_protocols_wlr::output_management::v1::client::{
    zwlr_output_configuration_head_v1::ZwlrOutputConfigurationHeadV1,
    zwlr_output_configuration_v1::{self, ZwlrOutputConfigurationV1},
    zwlr_output_head_v1::{self, ZwlrOutputHeadV1},
    zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
    zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
};

pub const ROTATIONS: [Transform; 4] = [Transform::Normal, Transform::_180, Transform::_90, Transform::_270];
pub const INTEGER_SCALES: [f64; 2] = [1.0, 2.0];
pub const FRACTIONAL_SCALES: [f64; 6] = [0.75, 1.0, 1.25, 1.5, 1.75, 2.0];

pub type Rect = (f64, f64, f64, f64);

#[derive(Clone, Debug)]
pub struct Mode {
    pub proxy: ZwlrOutputModeV1,
    pub width: i32,
    pub height: i32,
    pub refresh: i32,
    pub preferred: bool,
}

#[derive(Clone, Debug)]
pub struct Head {
    pub proxy: ZwlrOutputHeadV1,
    pub name: String,
    pub description: String,
    pub make: String,
    pub model: String,
    pub serial: String,
    pub modes: Vec<Mode>,
    pub enabled: bool,
    pub current_mode: Option<ZwlrOutputModeV1>,
    pub x: i32,
    pub y: i32,
    pub transform: Transform,
    pub scale: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pending {
    pub enabled: bool,
    pub size: Option<(i32, i32)>,
    pub refresh: Option<i32>,
    pub transform: Transform,
    pub scale: f64,
    pub position: (i32, i32),
}

impl Head {
    fn new(proxy: ZwlrOutputHeadV1) -> Self {
        Self {
            proxy,
            name: String::new(),
            description: String::new(),
            make: String::new(),
            model: String::new(),
            serial: String::new(),
            modes: Vec::new(),
            enabled: false,
            current_mode: None,
            x: 0,
            y: 0,
            transform: Transform::Normal,
            scale: 1.0,
        }
    }

    pub fn label(&self) -> String {
        let name = [self.make.trim(), self.model.trim()].iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(" ");
        if !name.is_empty() {
            name
        } else if !self.description.is_empty() {
            self.description.clone()
        } else {
            self.name.clone()
        }
    }

    pub fn key(&self) -> String {
        monitor_key(&self.name, &self.make, &self.model, &self.serial)
    }

    pub fn current(&self) -> Option<&Mode> {
        let current = self.current_mode.as_ref()?;
        self.modes.iter().find(|mode| mode.proxy == *current)
    }

    pub fn pending(&self) -> Pending {
        let mode = self.current().or_else(|| self.preferred());
        Pending {
            enabled: self.enabled,
            size: mode.map(|mode| (mode.width, mode.height)),
            refresh: mode.map(|mode| mode.refresh),
            transform: self.transform,
            scale: self.scale,
            position: (self.x, self.y),
        }
    }

    pub fn defaults(&self) -> Pending {
        let mode = self.preferred();
        Pending {
            enabled: true,
            size: mode.map(|mode| (mode.width, mode.height)),
            refresh: mode.map(|mode| mode.refresh),
            transform: Transform::Normal,
            scale: 1.0,
            position: (0, 0),
        }
    }

    fn preferred(&self) -> Option<&Mode> {
        self.modes.iter().find(|mode| mode.preferred).or_else(|| self.modes.first())
    }

    pub fn sizes(&self) -> Vec<(i32, i32)> {
        let mut sizes: Vec<(i32, i32)> = self.modes.iter().map(|mode| (mode.width, mode.height)).collect();
        sizes.sort_by_key(|&(width, height)| std::cmp::Reverse((i64::from(width) * i64::from(height), width)));
        sizes.dedup();
        sizes
    }

    pub fn refresh_rates(&self, size: (i32, i32)) -> Vec<i32> {
        let mut rates: Vec<i32> = self
            .modes
            .iter()
            .filter(|mode| (mode.width, mode.height) == size)
            .map(|mode| mode.refresh)
            .collect();
        rates.sort_by_key(|&rate| std::cmp::Reverse(rate));
        rates.dedup();
        rates
    }

    pub fn mode_for(&self, pending: &Pending) -> Option<&Mode> {
        let size = pending.size?;
        self.modes
            .iter()
            .filter(|mode| (mode.width, mode.height) == size)
            .find(|mode| Some(mode.refresh) == pending.refresh)
            .or_else(|| self.modes.iter().filter(|mode| (mode.width, mode.height) == size).max_by_key(|mode| mode.refresh))
    }
}

pub fn monitor_key(connector: &str, make: &str, model: &str, serial: &str) -> String {
    let serial = if serial.is_empty() || serial == "Unknown" {
        format!("connector {connector}")
    } else {
        serial.to_string()
    };
    [make, model, serial.as_str()]
        .map(|part| part.replace(['[', ']', '\n'], " "))
        .join(" / ")
}

pub fn logical_size(pending: &Pending) -> (f64, f64) {
    let (width, height) = pending.size.unwrap_or((1920, 1080));
    let (width, height) = match pending.transform {
        Transform::_90 | Transform::_270 | Transform::Flipped90 | Transform::Flipped270 => (height, width),
        _ => (width, height),
    };
    let scale = if pending.scale > 0.0 { pending.scale } else { 1.0 };
    (f64::from(width) / scale, f64::from(height) / scale)
}

pub fn preview(monitors: &[(bool, (i32, i32), (f64, f64))]) -> Vec<Rect> {
    let enabled: Vec<Rect> = monitors
        .iter()
        .filter(|monitor| monitor.0)
        .map(|&(_, (x, y), (width, height))| (f64::from(x), f64::from(y), width, height))
        .collect();
    let mut right = enabled.iter().map(|rect| rect.0 + rect.2).fold(0.0, f64::max);
    let top = enabled.iter().map(|rect| rect.1).reduce(f64::min).unwrap_or(0.0);
    monitors
        .iter()
        .map(|&(enabled, (x, y), (width, height))| {
            if enabled {
                return (f64::from(x), f64::from(y), width, height);
            }
            let rect = (right, top, width, height);
            right += width;
            rect
        })
        .collect()
}

pub fn row(sizes: &[(f64, f64)]) -> Vec<(i32, i32)> {
    let mut x: f64 = 0.0;
    sizes
        .iter()
        .map(|(width, _)| {
            let position = (x.round() as i32, 0);
            x += width;
            position
        })
        .collect()
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

fn touches(a: Rect, b: Rect) -> bool {
    let side = (a.0 + a.2 == b.0 || b.0 + b.2 == a.0) && a.1 < b.1 + b.3 && b.1 < a.1 + a.3;
    let stacked = (a.1 + a.3 == b.1 || b.1 + b.3 == a.1) && a.0 < b.0 + b.2 && b.0 < a.0 + a.2;
    side || stacked
}

pub fn needs_snap(moving: Rect, others: &[Rect]) -> bool {
    !others.is_empty()
        && (others.iter().any(|&other| overlaps(moving, other)) || !others.iter().any(|&other| touches(moving, other)))
}

fn edge(value: f64, targets: [f64; 2], threshold: f64) -> f64 {
    targets
        .into_iter()
        .filter(|target| (target - value).abs() <= threshold)
        .min_by(|a, b| (a - value).abs().total_cmp(&(b - value).abs()))
        .unwrap_or(value)
}

pub fn snap(moving: Rect, others: &[Rect], threshold: f64) -> (f64, f64) {
    let (x, y, width, height) = moving;
    let mut best: Option<((f64, f64), f64)> = None;
    for &(other_x, other_y, other_width, other_height) in others {
        let beside = edge(
            y.clamp(other_y - height + 1.0, other_y + other_height - 1.0),
            [other_y, other_y + other_height - height],
            threshold,
        );
        let stacked = edge(
            x.clamp(other_x - width + 1.0, other_x + other_width - 1.0),
            [other_x, other_x + other_width - width],
            threshold,
        );
        for candidate in [
            (other_x + other_width, beside),
            (other_x - width, beside),
            (stacked, other_y + other_height),
            (stacked, other_y - height),
        ] {
            let placed = (candidate.0.round(), candidate.1.round(), width, height);
            if others.iter().any(|&other| overlaps(placed, other)) {
                continue;
            }
            let distance = (placed.0 - x).powi(2) + (placed.1 - y).powi(2);
            if best.is_none_or(|(_, shortest)| distance < shortest) {
                best = Some(((placed.0, placed.1), distance));
            }
        }
    }
    best.map_or((x, y), |(position, _)| position)
}

#[derive(Default)]
pub struct Outputs {
    pub manager: Option<ZwlrOutputManagerV1>,
    pub heads: Vec<Head>,
    pub serial: u32,
    pub changed: bool,
}

impl Outputs {
    pub fn sorted(&self) -> Vec<Head> {
        let mut heads = self.heads.clone();
        heads.sort_by(|a, b| a.name.cmp(&b.name));
        heads
    }
}

pub struct Client {
    pub connection: Connection,
    pub queue: EventQueue<Outputs>,
    pub state: Outputs,
}

impl Client {
    pub fn connect() -> Option<Self> {
        let connection = Connection::connect_to_env().ok()?;
        let mut queue = connection.new_event_queue();
        connection.display().get_registry(&queue.handle(), ());
        let mut state = Outputs::default();
        queue.roundtrip(&mut state).ok()?;
        queue.roundtrip(&mut state).ok()?;
        state.manager.as_ref()?;
        Some(Self { connection, queue, state })
    }

    pub fn fd(&self) -> RawFd {
        self.connection.backend().poll_fd().as_raw_fd()
    }

    pub fn dispatch(&mut self) -> bool {
        if self.queue.dispatch_pending(&mut self.state).is_err() {
            return false;
        }
        if let Some(guard) = self.queue.prepare_read() {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => return false,
            }
        }
        self.queue.dispatch_pending(&mut self.state).is_ok()
    }

    pub fn apply(&mut self, wanted: &[(Head, Pending)]) {
        let Some(manager) = self.state.manager.clone() else {
            return;
        };
        let handle = self.queue.handle();
        let configuration = manager.create_configuration(self.state.serial, &handle, ());
        for (head, pending) in wanted {
            if !pending.enabled {
                configuration.disable_head(&head.proxy);
                continue;
            }
            let configured = configuration.enable_head(&head.proxy, &handle, ());
            if let Some(mode) = head.mode_for(pending) {
                configured.set_mode(&mode.proxy);
            }
            configured.set_position(pending.position.0, pending.position.1);
            configured.set_transform(pending.transform);
            configured.set_scale(pending.scale);
        }
        configuration.apply();
        let _ = self.connection.flush();
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for Outputs {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global { name, interface, version } = event
            && interface == ZwlrOutputManagerV1::interface().name
        {
            state.manager = Some(registry.bind(name, version.min(3), handle, ()));
        }
    }
}

impl Dispatch<ZwlrOutputManagerV1, ()> for Outputs {
    fn event(
        state: &mut Self,
        _: &ZwlrOutputManagerV1,
        event: zwlr_output_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_output_manager_v1::Event::Head { head } => state.heads.push(Head::new(head)),
            zwlr_output_manager_v1::Event::Done { serial } => {
                state.serial = serial;
                state.changed = true;
            }
            zwlr_output_manager_v1::Event::Finished => state.manager = None,
            _ => {}
        }
    }

    event_created_child!(Outputs, ZwlrOutputManagerV1, [
        zwlr_output_manager_v1::EVT_HEAD_OPCODE => (ZwlrOutputHeadV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputHeadV1, ()> for Outputs {
    fn event(
        state: &mut Self,
        proxy: &ZwlrOutputHeadV1,
        event: zwlr_output_head_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_output_head_v1::Event::Finished = event {
            state.heads.retain(|head| head.proxy != *proxy);
            return;
        }
        let Some(head) = state.heads.iter_mut().find(|head| head.proxy == *proxy) else {
            return;
        };
        match event {
            zwlr_output_head_v1::Event::Name { name } => head.name = name,
            zwlr_output_head_v1::Event::Description { description } => head.description = description,
            zwlr_output_head_v1::Event::Mode { mode } => head.modes.push(Mode {
                proxy: mode,
                width: 0,
                height: 0,
                refresh: 0,
                preferred: false,
            }),
            zwlr_output_head_v1::Event::Enabled { enabled } => head.enabled = enabled != 0,
            zwlr_output_head_v1::Event::CurrentMode { mode } => head.current_mode = Some(mode),
            zwlr_output_head_v1::Event::Position { x, y } => (head.x, head.y) = (x, y),
            zwlr_output_head_v1::Event::Transform { transform } => {
                if let WEnum::Value(transform) = transform {
                    head.transform = transform;
                }
            }
            zwlr_output_head_v1::Event::Scale { scale } => head.scale = scale,
            zwlr_output_head_v1::Event::Make { make } => head.make = make,
            zwlr_output_head_v1::Event::Model { model } => head.model = model,
            zwlr_output_head_v1::Event::SerialNumber { serial_number } => head.serial = serial_number,
            _ => {}
        }
    }

    event_created_child!(Outputs, ZwlrOutputHeadV1, [
        zwlr_output_head_v1::EVT_MODE_OPCODE => (ZwlrOutputModeV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputModeV1, ()> for Outputs {
    fn event(
        state: &mut Self,
        proxy: &ZwlrOutputModeV1,
        event: zwlr_output_mode_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        for head in &mut state.heads {
            if let zwlr_output_mode_v1::Event::Finished = event {
                head.modes.retain(|mode| mode.proxy != *proxy);
                continue;
            }
            let Some(mode) = head.modes.iter_mut().find(|mode| mode.proxy == *proxy) else {
                continue;
            };
            match event {
                zwlr_output_mode_v1::Event::Size { width, height } => (mode.width, mode.height) = (width, height),
                zwlr_output_mode_v1::Event::Refresh { refresh } => mode.refresh = refresh,
                zwlr_output_mode_v1::Event::Preferred => mode.preferred = true,
                _ => {}
            }
        }
    }
}

impl Dispatch<ZwlrOutputConfigurationV1, ()> for Outputs {
    fn event(
        state: &mut Self,
        configuration: &ZwlrOutputConfigurationV1,
        event: zwlr_output_configuration_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_output_configuration_v1::Event::Succeeded => {}
            zwlr_output_configuration_v1::Event::Failed => eprintln!("luconf: the compositor refused the display configuration"),
            zwlr_output_configuration_v1::Event::Cancelled => eprintln!("luconf: the displays changed before the configuration was applied"),
            _ => {}
        }
        configuration.destroy();
        state.changed = true;
    }
}

impl Dispatch<ZwlrOutputConfigurationHeadV1, ()> for Outputs {
    fn event(
        _: &mut Self,
        _: &ZwlrOutputConfigurationHeadV1,
        _: <ZwlrOutputConfigurationHeadV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

#[cfg(test)]
#[path = "../tests/outputs.rs"]
mod tests;
