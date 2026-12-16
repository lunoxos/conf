mod zones;

use gtk4::{Builder, DrawingArea, DropDown, GestureClick, Picture, StringList, Switch, cairo, gdk, gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};
use zones::{Area, Zone};

const MAP: &str = include_str!("map.svg");
const TIME_ZONES: &str = include_str!("time_zones.geojson");
const FIRST_DAYS: [&str; 3] = ["locale", "sunday", "monday"];

struct Page {
    zones: Vec<Zone>,
    land: RefCell<Rc<Vec<Vec<(f64, f64)>>>>,
    areas: RefCell<Rc<Vec<Area>>>,
    regions: Vec<String>,
    cities: RefCell<Vec<String>>,
    current: RefCell<Option<String>>,
    updating: Cell<bool>,
    region: DropDown,
    city: DropDown,
    network: Switch,
    marker: DrawingArea,
    timedate: RefCell<Option<gio::DBusProxy>>,
}

pub fn setup(builder: &Builder) {
    let (Some(map), Some(marker), Some(region), Some(city), Some(network)) = (
        builder.object::<Picture>("map"),
        builder.object::<DrawingArea>("marker"),
        builder.object::<DropDown>("region"),
        builder.object::<DropDown>("city"),
        builder.object::<Switch>("network-time"),
    ) else {
        eprintln!("luconf: date-time.ui needs map, marker, region, city and network-time");
        return;
    };
    format_section(builder);
    map.set_paintable(Some(&gdk::Paintable::new_empty(360, 180)));

    let zones = zones::load();
    let mut regions: Vec<String> = zones.iter().map(|zone| zone.region().to_string()).collect();
    regions.dedup();
    region.set_model(Some(&StringList::new(&regions.iter().map(String::as_str).collect::<Vec<_>>())));
    for widget in [region.upcast_ref::<gtk4::Widget>(), city.upcast_ref(), network.upcast_ref()] {
        widget.set_sensitive(false);
    }
    let page = Rc::new(Page {
        zones,
        land: RefCell::default(),
        areas: RefCell::default(),
        regions,
        cities: RefCell::default(),
        current: RefCell::default(),
        updating: Cell::new(false),
        region,
        city,
        network,
        marker,
        timedate: RefCell::default(),
    });

    let weak = Rc::downgrade(&page);
    page.marker.set_draw_func(move |area, cairo, width, height| {
        let Some(page) = weak.upgrade() else {
            return;
        };
        let (width, height) = (f64::from(width), f64::from(height));
        let selected = page.current_zone().and_then(|zone| zone.offset);
        let foreground = area.color();
        cairo.set_line_width(0.6);
        cairo.set_line_join(cairo::LineJoin::Round);
        cairo.set_fill_rule(cairo::FillRule::EvenOdd);
        cairo.new_path();
        trace(cairo, page.land.borrow().iter(), width, height);
        cairo.set_source_rgb(0x44 as f64 / 255.0, 0x44 as f64 / 255.0, 0x44 as f64 / 255.0);
        let _ = cairo.fill();
        for zone_area in page.areas.borrow().iter() {
            cairo.new_path();
            trace(cairo, &zone_area.rings, width, height);
            if selected == Some(zone_area.offset) {
                cairo.set_source_rgba(0x35 as f64 / 255.0, 0x84 as f64 / 255.0, 0xe4 as f64 / 255.0, 0.35);
                let _ = cairo.fill_preserve();
            }
            cairo.set_source_rgba(foreground.red().into(), foreground.green().into(), foreground.blue().into(), 0.25);
            let _ = cairo.stroke();
        }
        if let Some(zone) = page.current_zone() {
            let x = (zone.longitude + 180.0) / 360.0 * width;
            let y = (90.0 - zone.latitude) / 180.0 * height;
            cairo.arc(x, y, 5.0, 0.0, std::f64::consts::TAU);
            cairo.set_source_rgb(1.0, 1.0, 1.0);
            let _ = cairo.fill();
            cairo.arc(x, y, 3.5, 0.0, std::f64::consts::TAU);
            cairo.set_source_rgb(0x35 as f64 / 255.0, 0x84 as f64 / 255.0, 0xe4 as f64 / 255.0);
            let _ = cairo.fill();
        }
    });

    let weak = Rc::downgrade(&page);
    page.region.connect_selected_notify(move |region| {
        if let Some(page) = weak.upgrade()
            && !page.updating.get()
            && let Some(name) = page.regions.get(region.selected() as usize)
        {
            page.fill_cities(name);
        }
    });
    let weak = Rc::downgrade(&page);
    page.city.connect_selected_notify(move |city| {
        if let Some(page) = weak.upgrade()
            && !page.updating.get()
            && let Some(zone) = page.cities.borrow().get(city.selected() as usize).cloned()
        {
            page.set_timezone(zone);
        }
    });
    let weak = Rc::downgrade(&page);
    page.network.connect_active_notify(move |network| {
        if let Some(page) = weak.upgrade()
            && !page.updating.get()
        {
            page.call("SetNTP", (network.is_active(), true).to_variant());
        }
    });

    connect_timedate(Rc::downgrade(&page));
    load_areas(Rc::downgrade(&page));
    let click = GestureClick::new();
    click.connect_released(move |gesture, _, x, y| {
        let Some(widget) = gesture.widget() else {
            return;
        };
        if page.timedate.borrow().is_none() || widget.width() == 0 || widget.height() == 0 {
            return;
        }
        let longitude = x / f64::from(widget.width()) * 360.0 - 180.0;
        let latitude = 90.0 - y / f64::from(widget.height()) * 180.0;
        let areas = page.areas.borrow().clone();
        let clicked = zones::area_at(&areas, longitude, latitude).map(|area| area.offset);
        let inside = page.zones.iter().filter(|zone| clicked.is_some() && zone.offset == clicked);
        let found = zones::nearest(inside, latitude, longitude).or_else(|| zones::nearest(&page.zones, latitude, longitude));
        if let Some(zone) = found.map(|zone| zone.name.clone()) {
            page.show(Some(&zone));
            page.set_timezone(zone);
        }
    });
    map.add_controller(click);
}

impl Page {
    fn current_zone(&self) -> Option<&Zone> {
        let current = self.current.borrow();
        self.zones.iter().find(|zone| Some(&zone.name) == current.as_ref())
    }

    fn fill_cities(&self, region: &str) {
        let zones: Vec<&Zone> = self.zones.iter().filter(|zone| zone.region() == region).collect();
        let mut cities: Vec<(String, String)> = zones.iter().map(|zone| (zone.city(), zone.name.clone())).collect();
        cities.sort();
        *self.cities.borrow_mut() = cities.iter().map(|(_, name)| name.clone()).collect();
        let labels: Vec<&str> = cities.iter().map(|(city, _)| city.as_str()).collect();
        self.city.set_model(Some(&StringList::new(&labels)));
    }

    fn show(&self, zone: Option<&str>) {
        self.updating.set(true);
        *self.current.borrow_mut() = zone.map(str::to_owned);
        let found = self.current_zone().cloned();
        match found {
            Some(found) => {
                let region = found.region().to_string();
                let index = self.regions.iter().position(|known| *known == region);
                self.region.set_selected(index.map_or(gtk4::INVALID_LIST_POSITION, |index| index as u32));
                self.fill_cities(&region);
                let index = self.cities.borrow().iter().position(|name| *name == found.name);
                self.city.set_selected(index.map_or(gtk4::INVALID_LIST_POSITION, |index| index as u32));
            }
            None => {
                self.region.set_selected(gtk4::INVALID_LIST_POSITION);
                self.city.set_model(None::<&gio::ListModel>);
            }
        }
        self.marker.queue_draw();
        self.updating.set(false);
    }

    fn sync(&self) {
        let Some(proxy) = self.timedate.borrow().clone() else {
            return;
        };
        let zone = proxy.cached_property("Timezone").and_then(|value| value.str().map(str::to_owned));
        self.show(zone.as_deref());
        self.updating.set(true);
        self.network.set_active(proxy.cached_property("NTP").and_then(|value| value.get()).unwrap_or(false));
        self.network.set_sensitive(proxy.cached_property("CanNTP").and_then(|value| value.get()).unwrap_or(false));
        self.updating.set(false);
    }

    fn set_timezone(self: &Rc<Self>, zone: String) {
        self.call("SetTimezone", (zone, true).to_variant());
    }

    fn call(self: &Rc<Self>, method: &'static str, arguments: glib::Variant) {
        let Some(proxy) = self.timedate.borrow().clone() else {
            return;
        };
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = proxy
                .call_future(method, Some(&arguments), gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION, -1)
                .await;
            if let Err(error) = result {
                eprintln!("luconf: timedated {method} failed: {error}");
                if let Some(page) = weak.upgrade() {
                    page.sync();
                }
            }
        });
    }
}

fn connect_timedate(page: Weak<Page>) {
    glib::spawn_future_local(async move {
        let proxy = gio::DBusProxy::for_bus_future(
            gio::BusType::System,
            gio::DBusProxyFlags::NONE,
            None,
            "org.freedesktop.timedate1",
            "/org/freedesktop/timedate1",
            "org.freedesktop.timedate1",
        )
        .await;
        let proxy = match proxy {
            Ok(proxy) => proxy,
            Err(error) => {
                eprintln!("luconf: cannot reach timedated: {error}");
                return;
            }
        };
        let Some(current) = page.upgrade() else {
            return;
        };
        let weak = page.clone();
        proxy.connect_local("g-properties-changed", false, move |_| {
            if let Some(page) = weak.upgrade() {
                page.sync();
            }
            None
        });
        *current.timedate.borrow_mut() = Some(proxy);
        current.region.set_sensitive(true);
        current.city.set_sensitive(true);
        current.sync();
    });
}

fn load_areas(page: Weak<Page>) {
    glib::spawn_future_local(async move {
        let Ok((land, areas)) = gio::spawn_blocking(|| (zones::parse_land(MAP), zones::parse_areas(TIME_ZONES))).await else {
            return;
        };
        if let Some(page) = page.upgrade() {
            *page.land.borrow_mut() = Rc::new(land);
            *page.areas.borrow_mut() = Rc::new(areas);
            page.marker.queue_draw();
        }
    });
}

fn trace<'a>(cairo: &cairo::Context, rings: impl IntoIterator<Item = &'a Vec<(f64, f64)>>, width: f64, height: f64) {
    for ring in rings {
        for (index, &(longitude, latitude)) in ring.iter().enumerate() {
            let (x, y) = ((longitude + 180.0) / 360.0 * width, (90.0 - latitude) / 180.0 * height);
            if index == 0 {
                cairo.move_to(x, y);
            } else {
                cairo.line_to(x, y);
            }
        }
        cairo.close_path();
    }
}

fn format_section(builder: &Builder) {
    let Some(clock) = lunox_conf::plugin_settings("clock") else {
        return;
    };
    for (id, key) in [("use-24h", "use-24h"), ("show-date", "show-date"), ("show-seconds", "show-seconds")] {
        if let Some(switch) = builder.object::<glib::Object>(id) {
            clock.bind(key, &switch, "active").build();
        }
    }
    if let Some(first_day) = builder.object::<glib::Object>("first-day") {
        clock
            .bind("first-day-of-week", &first_day, "selected")
            .mapping(|variant, _| {
                let day = variant.str()?;
                FIRST_DAYS.iter().position(|known| *known == day).map(|index| (index as u32).to_value())
            })
            .set_mapping(|value, _| FIRST_DAYS.get(value.get::<u32>().ok()? as usize).map(|day| (*day).to_variant()))
            .build();
    }
}
