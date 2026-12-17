use crate::outputs::Rect;
use gtk4::{glib, prelude::*, subclass::prelude::*};

const PADDING: f64 = 24.0;

mod imp {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    pub struct MonitorArea {
        pub monitors: RefCell<Vec<(gtk4::Widget, Rect)>>,
        pub view: Cell<(f64, f64, f64)>,
        pub frozen: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MonitorArea {
        const NAME: &'static str = "LuconfMonitorArea";
        type Type = super::MonitorArea;
        type ParentType = gtk4::Widget;
    }

    impl ObjectImpl for MonitorArea {
        fn dispose(&self) {
            for (widget, _) in self.monitors.take() {
                widget.unparent();
            }
        }
    }

    impl WidgetImpl for MonitorArea {
        fn measure(&self, _orientation: gtk4::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            (0, 0, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let monitors = self.monitors.borrow();
            if !self.frozen.get() {
                let left = monitors.iter().map(|(_, rect)| rect.0).reduce(f64::min).unwrap_or(0.0);
                let top = monitors.iter().map(|(_, rect)| rect.1).reduce(f64::min).unwrap_or(0.0);
                let right = monitors.iter().map(|(_, rect)| rect.0 + rect.2).reduce(f64::max).unwrap_or(0.0);
                let bottom = monitors.iter().map(|(_, rect)| rect.1 + rect.3).reduce(f64::max).unwrap_or(0.0);
                if right <= left || bottom <= top {
                    return;
                }
                let scale = ((f64::from(width) - 2.0 * PADDING) / (right - left))
                    .min((f64::from(height) - 2.0 * PADDING) / (bottom - top))
                    .max(0.0);
                let x = (f64::from(width) - (right - left) * scale) / 2.0 - left * scale;
                let y = (f64::from(height) - (bottom - top) * scale) / 2.0 - top * scale;
                self.view.set((scale, x, y));
            }
            let (scale, x, y) = self.view.get();
            for (widget, rect) in monitors.iter() {
                let (minimum_width, _, _, _) = widget.measure(gtk4::Orientation::Horizontal, -1);
                let (minimum_height, _, _, _) = widget.measure(gtk4::Orientation::Vertical, -1);
                let allocation = gtk4::Allocation::new(
                    (x + rect.0 * scale).round() as i32,
                    (y + rect.1 * scale).round() as i32,
                    ((rect.2 * scale).round() as i32).max(minimum_width),
                    ((rect.3 * scale).round() as i32).max(minimum_height),
                );
                widget.size_allocate(&allocation, -1);
            }
        }
    }
}

glib::wrapper! {
    pub struct MonitorArea(ObjectSubclass<imp::MonitorArea>)
        @extends gtk4::Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

impl Default for MonitorArea {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl MonitorArea {
    pub fn set_monitors(&self, monitors: Vec<(gtk4::Widget, Rect)>) {
        for (widget, _) in self.imp().monitors.take() {
            widget.unparent();
        }
        for (widget, _) in &monitors {
            widget.set_parent(self);
        }
        *self.imp().monitors.borrow_mut() = monitors;
        self.queue_resize();
    }

    pub fn scale(&self) -> f64 {
        self.imp().view.get().0
    }

    pub fn rect(&self, index: usize) -> Option<Rect> {
        self.imp().monitors.borrow().get(index).map(|(_, rect)| *rect)
    }

    pub fn monitor_at(&self, x: f64, y: f64) -> Option<usize> {
        let (scale, left, top) = self.imp().view.get();
        let (x, y) = ((x - left) / scale, (y - top) / scale);
        self.imp()
            .monitors
            .borrow()
            .iter()
            .rposition(|(_, rect)| x >= rect.0 && x < rect.0 + rect.2 && y >= rect.1 && y < rect.1 + rect.3)
    }

    pub fn move_monitor(&self, index: usize, x: f64, y: f64) {
        let (scale, left, top) = self.imp().view.get();
        if scale <= 0.0 {
            return;
        }
        if let Some((_, rect)) = self.imp().monitors.borrow_mut().get_mut(index) {
            rect.0 = x.min((f64::from(self.width()) - left) / scale - rect.2).max(-left / scale);
            rect.1 = y.min((f64::from(self.height()) - top) / scale - rect.3).max(-top / scale);
        }
        self.queue_allocate();
    }

    pub fn freeze(&self, frozen: bool) {
        self.imp().frozen.set(frozen);
        self.queue_allocate();
    }
}
