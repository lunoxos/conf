mod area;
mod identify;
mod outputs;

use area::MonitorArea;
use gtk4::{Builder, Button, DropDown, Label, StringList, Switch, gio, glib, prelude::*};
use outputs::{Client, FRACTIONAL_SCALES, Head, INTEGER_SCALES, Pending, ROTATIONS, Rect};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};

const SCALE_MODES: [&str; 2] = ["scale-down", "scale-up"];
const DRAG_THRESHOLD: f64 = 4.0;
const SNAP_DISTANCE: f64 = 24.0;

struct Page {
    client: RefCell<Client>,
    pending: RefCell<HashMap<String, Pending>>,
    primary: RefCell<String>,
    selected: Cell<usize>,
    updating: Cell<bool>,
    compositor: Option<gio::Settings>,
    area: MonitorArea,
    display: DropDown,
    identify: RefCell<Vec<gtk4::Window>>,
    primary_button: Button,
    enabled: Switch,
    resolution: DropDown,
    refresh: DropDown,
    rotation: DropDown,
    scale: DropDown,
    reset: glib::WeakRef<Button>,
    cancel: glib::WeakRef<Button>,
    apply: glib::WeakRef<Button>,
}

pub fn setup(builder: &Builder) {
    let compositor = lunox_conf::system_settings("org.lunox.compositor");
    settings_tab(builder, compositor.as_ref());
    let (
        Some(monitors),
        Some(display),
        Some(primary_button),
        Some(enabled),
        Some(resolution),
        Some(refresh),
        Some(rotation),
        Some(scale),
        Some(reset),
        Some(cancel),
        Some(apply),
    ) = (
        builder.object::<gtk4::Overlay>("monitors"),
        builder.object::<DropDown>("display"),
        builder.object::<Button>("primary"),
        builder.object::<Switch>("enabled"),
        builder.object::<DropDown>("resolution"),
        builder.object::<DropDown>("refresh"),
        builder.object::<DropDown>("rotation"),
        builder.object::<DropDown>("scale"),
        builder.object::<Button>("reset"),
        builder.object::<Button>("cancel"),
        builder.object::<Button>("apply"),
    )
    else {
        eprintln!("luconf: display.ui is missing a widget of the Layout tab");
        return;
    };
    let Some(client) = Client::connect() else {
        eprintln!("luconf: the compositor does not offer wlr-output-management");
        return;
    };
    if let Some(size) = builder.object::<gtk4::Picture>("monitors-size") {
        size.set_paintable(Some(&gtk4::gdk::Paintable::new_empty(360, 180)));
    }
    let area = MonitorArea::default();
    monitors.add_overlay(&area);

    let page = Rc::new(Page {
        client: RefCell::new(client),
        pending: RefCell::default(),
        primary: RefCell::default(),
        selected: Cell::new(0),
        updating: Cell::new(false),
        compositor,
        area,
        display,
        identify: RefCell::default(),
        primary_button,
        enabled,
        resolution,
        refresh,
        rotation,
        scale,
        reset: reset.downgrade(),
        cancel: cancel.downgrade(),
        apply: apply.downgrade(),
    });
    page.revert();
    watch(&page);
    connect_rows(&page);
    connect_drag(&page);
    if let Some(compositor) = &page.compositor {
        let weak = Rc::downgrade(&page);
        compositor.connect_changed(Some("enable-fractional-scaling"), move |_, _| {
            if let Some(page) = weak.upgrade() {
                page.show();
            }
        });
    }

    {
        let page = page.clone();
        reset.connect_clicked(move |_| {
            *page.pending.borrow_mut() = page.defaults();
            page.primary.borrow_mut().clear();
            page.show();
        });
    }
    {
        let page = page.clone();
        cancel.connect_clicked(move |_| page.revert());
    }
    apply.connect_clicked(move |_| page.apply());
}

fn settings_tab(builder: &Builder, compositor: Option<&gio::Settings>) {
    let Some(compositor) = compositor else {
        return;
    };
    for (id, key) in [("orientation-lock", "orientation-lock"), ("fractional", "enable-fractional-scaling")] {
        if let Some(switch) = builder.object::<glib::Object>(id) {
            compositor.bind(key, &switch, "active").build();
        }
    }
    if let Some(mode) = builder.object::<glib::Object>("fractional-mode") {
        compositor
            .bind("fractional-scaling-mode", &mode, "selected")
            .mapping(|variant, _| {
                let mode = variant.str()?;
                SCALE_MODES.iter().position(|known| *known == mode).map(|index| (index as u32).to_value())
            })
            .set_mapping(|value, _| SCALE_MODES.get(value.get::<u32>().ok()? as usize).map(|mode| (*mode).to_variant()))
            .build();
    }
}

fn watch(page: &Rc<Page>) {
    let weak = Rc::downgrade(page);
    let fd = page.client.borrow().fd();
    glib::unix_fd_add_local(fd, glib::IOCondition::IN | glib::IOCondition::HUP | glib::IOCondition::ERR, move |_, _| {
        let Some(page) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let (alive, changed) = {
            let mut client = page.client.borrow_mut();
            let alive = client.dispatch();
            (alive, std::mem::take(&mut client.state.changed))
        };
        if changed {
            page.revert();
        }
        if alive { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
    });
}

fn connect_drag(page: &Rc<Page>) {
    let drag = gtk4::GestureDrag::new();
    let grabbed: Rc<Cell<Option<(usize, Rect)>>> = Rc::default();
    let weak = Rc::downgrade(page);
    let held = grabbed.clone();
    drag.connect_drag_begin(move |_, x, y| {
        let Some(page) = weak.upgrade() else {
            return;
        };
        let movable = |index: usize| page.is_enabled(index) && !page.enabled_rects_except(index).is_empty();
        held.set(
            page.area
                .monitor_at(x, y)
                .filter(|&index| movable(index))
                .and_then(|index| Some((index, page.area.rect(index)?))),
        );
        page.area.freeze(true);
    });
    let weak = Rc::downgrade(page);
    let held = grabbed.clone();
    drag.connect_drag_update(move |_, dx, dy| {
        if let (Some(page), Some((index, rect))) = (weak.upgrade(), held.get())
            && page.area.scale() > 0.0
        {
            let scale = page.area.scale();
            page.area.move_monitor(index, rect.0 + dx / scale, rect.1 + dy / scale);
        }
    });
    let weak = Rc::downgrade(page);
    drag.connect_drag_end(move |_, dx, dy| {
        let Some(page) = weak.upgrade() else {
            return;
        };
        page.area.freeze(false);
        let Some((index, rect)) = grabbed.take() else {
            return;
        };
        let scale = page.area.scale();
        if dx.hypot(dy) >= DRAG_THRESHOLD && scale > 0.0 {
            page.drop_monitor(index, (rect.0 + dx / scale, rect.1 + dy / scale, rect.2, rect.3), SNAP_DISTANCE / scale);
        }
        page.show();
    });
    page.area.add_controller(drag);
}

fn rect_of(pending: &Pending) -> Rect {
    let (width, height) = outputs::logical_size(pending);
    (f64::from(pending.position.0), f64::from(pending.position.1), width, height)
}

fn connect_rows(page: &Rc<Page>) {
    let edit = |page: &Weak<Page>, change: &dyn Fn(&Page, &Head, &mut Pending)| {
        let Some(page) = page.upgrade() else {
            return;
        };
        if page.updating.get() {
            return;
        }
        let Some(head) = page.selected_head() else {
            return;
        };
        if let Some(pending) = page.pending.borrow_mut().get_mut(&head.name) {
            change(&page, &head, pending);
        }
        page.settle(&head.name);
        glib::idle_add_local_once(move || page.show());
    };
    let weak = Rc::downgrade(page);
    page.display.connect_selected_notify(move |dropdown| {
        if let Some(page) = weak.upgrade()
            && !page.updating.get()
            && dropdown.selected() != gtk4::INVALID_LIST_POSITION
        {
            page.selected.set(dropdown.selected() as usize);
            glib::idle_add_local_once(move || page.show());
        }
    });
    let weak = Rc::downgrade(page);
    page.area.connect_map(move |_| {
        if let Some(page) = weak.upgrade() {
            page.identify();
        }
    });
    let weak = Rc::downgrade(page);
    page.area.connect_unmap(move |_| {
        if let Some(page) = weak.upgrade() {
            page.forget_identify();
        }
    });
    let weak = Rc::downgrade(page);
    page.enabled.connect_active_notify(move |switch| {
        let active = switch.is_active();
        edit(&weak, &|_, _, pending| pending.enabled = active);
    });
    let weak = Rc::downgrade(page);
    page.resolution.connect_selected_notify(move |dropdown| {
        let index = dropdown.selected() as usize;
        edit(&weak, &|_, head, pending| {
            if let Some(&size) = head.sizes().get(index) {
                pending.size = Some(size);
                pending.refresh = head.refresh_rates(size).first().copied();
            }
        });
    });
    let weak = Rc::downgrade(page);
    page.refresh.connect_selected_notify(move |dropdown| {
        let index = dropdown.selected() as usize;
        edit(&weak, &|_, head, pending| {
            if let Some(size) = pending.size
                && let Some(&rate) = head.refresh_rates(size).get(index)
            {
                pending.refresh = Some(rate);
            }
        });
    });
    let weak = Rc::downgrade(page);
    page.rotation.connect_selected_notify(move |dropdown| {
        let index = dropdown.selected() as usize;
        edit(&weak, &|_, _, pending| {
            if let Some(&transform) = ROTATIONS.get(index) {
                pending.transform = transform;
            }
        });
    });
    let weak = Rc::downgrade(page);
    page.scale.connect_selected_notify(move |dropdown| {
        let index = dropdown.selected() as usize;
        edit(&weak, &|page, _, pending| {
            if let Some(&scale) = page.scales().get(index) {
                pending.scale = scale;
            }
        });
    });
    let weak = Rc::downgrade(page);
    page.primary_button.connect_clicked(move |_| {
        if let Some(page) = weak.upgrade()
            && let Some(head) = page.selected_head()
        {
            *page.primary.borrow_mut() = head.key();
            page.show();
        }
    });
}

impl Page {
    fn heads(&self) -> Vec<Head> {
        self.client.borrow().state.sorted()
    }

    fn selected_head(&self) -> Option<Head> {
        let heads = self.heads();
        heads.get(self.selected.get().min(heads.len().saturating_sub(1))).cloned()
    }

    fn is_enabled(&self, index: usize) -> bool {
        let pending = self.pending.borrow();
        self.heads().get(index).and_then(|head| pending.get(&head.name)).is_some_and(|pending| pending.enabled)
    }

    fn enabled_rects(&self, except: &str) -> Vec<Rect> {
        let pending = self.pending.borrow();
        self.heads()
            .iter()
            .filter(|head| head.name != except)
            .filter_map(|head| pending.get(&head.name).filter(|pending| pending.enabled).map(rect_of))
            .collect()
    }

    fn enabled_rects_except(&self, index: usize) -> Vec<Rect> {
        self.heads().get(index).map(|head| self.enabled_rects(&head.name)).unwrap_or_default()
    }

    fn identify(&self) {
        self.forget_identify();
        if !self.area.is_mapped() {
            return;
        }
        let labels: Vec<(String, String, String)> = self
            .heads()
            .iter()
            .enumerate()
            .filter(|(_, head)| head.enabled)
            .map(|(index, head)| (head.name.clone(), (index + 1).to_string(), head.label()))
            .collect();
        *self.identify.borrow_mut() = identify::windows(&labels);
    }

    fn forget_identify(&self) {
        for window in self.identify.take() {
            window.destroy();
        }
    }

    fn place(&self, name: &str, position: (f64, f64)) {
        if let Some(pending) = self.pending.borrow_mut().get_mut(name) {
            pending.position = (position.0.round() as i32, position.1.round() as i32);
        }
    }

    fn drop_monitor(&self, index: usize, moving: Rect, threshold: f64) {
        let Some(head) = self.heads().into_iter().nth(index) else {
            return;
        };
        let others = self.enabled_rects(&head.name);
        if !others.is_empty() {
            self.place(&head.name, outputs::snap(moving, &others, threshold));
        }
    }

    fn settle(&self, name: &str) {
        let Some(moving) = self.pending.borrow().get(name).filter(|pending| pending.enabled).map(rect_of) else {
            return;
        };
        let others = self.enabled_rects(name);
        if outputs::needs_snap(moving, &others) {
            self.place(name, outputs::snap(moving, &others, 0.0));
        }
    }

    fn scales(&self) -> &'static [f64] {
        if self.compositor.as_ref().is_some_and(|settings| settings.boolean("enable-fractional-scaling")) {
            &FRACTIONAL_SCALES
        } else {
            &INTEGER_SCALES
        }
    }

    fn current(&self) -> HashMap<String, Pending> {
        self.heads().iter().map(|head| (head.name.clone(), head.pending())).collect()
    }

    fn current_primary(&self) -> String {
        self.compositor
            .as_ref()
            .map(|settings| settings.string("primary-monitor").to_string())
            .unwrap_or_default()
    }

    fn defaults(&self) -> HashMap<String, Pending> {
        let heads = self.heads();
        let mut defaults: HashMap<String, Pending> = heads.iter().map(|head| (head.name.clone(), head.defaults())).collect();
        let sizes: Vec<(f64, f64)> = heads.iter().map(|head| outputs::logical_size(&defaults[&head.name])).collect();
        for (head, position) in heads.iter().zip(outputs::row(&sizes)) {
            if let Some(pending) = defaults.get_mut(&head.name) {
                pending.position = position;
            }
        }
        defaults
    }

    fn revert(self: &Rc<Self>) {
        *self.pending.borrow_mut() = self.current();
        *self.primary.borrow_mut() = self.current_primary();
        self.show();
        self.identify();
    }

    fn update_buttons(&self) {
        let pending = self.pending.borrow();
        let primary = self.primary.borrow();
        let is_default = *pending == self.defaults() && primary.is_empty();
        let changed = *pending != self.current() || *primary != self.current_primary();
        if let Some(reset) = self.reset.upgrade() {
            reset.set_sensitive(!is_default);
        }
        for button in [self.cancel.upgrade(), self.apply.upgrade()].into_iter().flatten() {
            button.set_sensitive(changed);
        }
    }

    fn apply(&self) {
        let mut wanted: Vec<(Head, Pending)> = {
            let pending = self.pending.borrow();
            self.heads()
                .into_iter()
                .filter_map(|head| {
                    let wanted = pending.get(&head.name).copied()?;
                    Some((head, wanted))
                })
                .collect()
        };
        let enabled = || wanted.iter().filter(|(_, pending)| pending.enabled).map(|(_, pending)| pending.position);
        let left = enabled().map(|position| position.0).min().unwrap_or(0);
        let top = enabled().map(|position| position.1).min().unwrap_or(0);
        for (_, pending) in &mut wanted {
            pending.position = (pending.position.0 - left, pending.position.1 - top);
        }
        self.client.borrow_mut().apply(&wanted);
        if let Some(settings) = &self.compositor
            && let Err(error) = settings.set_string("primary-monitor", &self.primary.borrow())
        {
            eprintln!("luconf: cannot set the primary monitor: {error}");
        }
    }

    fn show(self: &Rc<Self>) {
        let heads = self.heads();
        if heads.is_empty() {
            return;
        }
        self.updating.set(true);
        let selected = self.selected.get().min(heads.len() - 1);
        let pending = self.pending.borrow().clone();
        let state = |head: &Head| pending.get(&head.name).copied().unwrap_or_else(|| head.pending());

        let geometry: Vec<(bool, (i32, i32), (f64, f64))> = heads
            .iter()
            .map(|head| (state(head).enabled, state(head).position, outputs::logical_size(&state(head))))
            .collect();
        let rects = outputs::preview(&geometry);
        let mut monitors = Vec::new();
        for (index, (head, rect)) in heads.iter().zip(rects).enumerate() {
            let number = Label::builder()
                .label((index + 1).to_string())
                .halign(gtk4::Align::Start)
                .valign(gtk4::Align::Start)
                .margin_top(6)
                .margin_start(6)
                .build();
            let monitor = gtk4::Frame::builder().child(&number).can_target(false).build();
            if !state(head).enabled {
                monitor.set_opacity(0.5);
            }
            monitors.push((monitor.upcast::<gtk4::Widget>(), rect));
        }
        self.area.set_monitors(monitors);

        let head = &heads[selected];
        let current = state(head);
        let names: Vec<String> = heads.iter().map(Head::label).collect();
        set_choices(&self.display, &names, Some(selected));
        let others_enabled = heads.iter().enumerate().any(|(index, other)| index != selected && state(other).enabled);
        self.enabled.set_active(current.enabled);
        self.enabled.set_sensitive(!current.enabled || others_enabled);
        self.primary_button.set_sensitive(heads.len() > 1 && current.enabled && *self.primary.borrow() != head.key());

        let sizes = head.sizes();
        let labels: Vec<String> = sizes.iter().map(|(width, height)| format!("{width} × {height}")).collect();
        set_choices(&self.resolution, &labels, current.size.and_then(|size| sizes.iter().position(|known| *known == size)));

        let rates = current.size.map(|size| head.refresh_rates(size)).unwrap_or_default();
        let labels: Vec<String> = rates.iter().map(|rate| format!("{:.2} Hz", f64::from(*rate) / 1000.0)).collect();
        set_choices(&self.refresh, &labels, current.refresh.and_then(|rate| rates.iter().position(|known| *known == rate)));

        self.rotation.set_selected(
            ROTATIONS
                .iter()
                .position(|transform| *transform == current.transform)
                .map_or(gtk4::INVALID_LIST_POSITION, |index| index as u32),
        );

        let scales = self.scales();
        let labels: Vec<String> = scales.iter().map(|scale| format!("{}%", (scale * 100.0).round())).collect();
        set_choices(&self.scale, &labels, scales.iter().position(|scale| (scale - current.scale).abs() < 0.001));

        for widget in [self.resolution.upcast_ref::<gtk4::Widget>(), self.refresh.upcast_ref(), self.rotation.upcast_ref(), self.scale.upcast_ref()] {
            widget.set_sensitive(current.enabled);
        }
        self.update_buttons();
        self.updating.set(false);
    }
}

fn set_choices(dropdown: &DropDown, labels: &[String], selected: Option<usize>) {
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    dropdown.set_model(Some(&StringList::new(&labels)));
    dropdown.set_selected(selected.map_or(gtk4::INVALID_LIST_POSITION, |index| index as u32));
}
