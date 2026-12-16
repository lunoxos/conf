use gtk4::{glib, prelude::*, subclass::prelude::*};

const PADDING: f64 = 24.0;

mod imp {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    pub struct MonitorArea {
        pub monitors: RefCell<Vec<(gtk4::Widget, (f64, f64, f64, f64))>>,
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
            let right = monitors.iter().map(|(_, (x, _, w, _))| x + w).fold(0.0, f64::max);
            let bottom = monitors.iter().map(|(_, (_, y, _, h))| y + h).fold(0.0, f64::max);
            if right <= 0.0 || bottom <= 0.0 {
                return;
            }
            let scale = ((f64::from(width) - 2.0 * PADDING) / right).min((f64::from(height) - 2.0 * PADDING) / bottom).max(0.0);
            let left = (f64::from(width) - right * scale) / 2.0;
            let top = (f64::from(height) - bottom * scale) / 2.0;
            for (widget, (x, y, w, h)) in monitors.iter() {
                let (minimum_width, _, _, _) = widget.measure(gtk4::Orientation::Horizontal, -1);
                let (minimum_height, _, _, _) = widget.measure(gtk4::Orientation::Vertical, -1);
                let allocation = gtk4::Allocation::new(
                    (left + x * scale).round() as i32,
                    (top + y * scale).round() as i32,
                    ((w * scale).round() as i32).max(minimum_width),
                    ((h * scale).round() as i32).max(minimum_height),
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
    pub fn set_monitors(&self, monitors: Vec<(gtk4::Widget, (f64, f64, f64, f64))>) {
        for (widget, _) in self.imp().monitors.take() {
            widget.unparent();
        }
        for (widget, _) in &monitors {
            widget.set_parent(self);
        }
        *self.imp().monitors.borrow_mut() = monitors;
        self.queue_resize();
    }
}
