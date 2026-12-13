//! A wrapper that never measures or allocates its child below its minimum width.
//!
//! The island's stacks animate their size between pages (`interpolate-size`).
//! Meanwhile they give the new page less than its minimum width, and GTK warns
//! ("Trying to measure … for width of 345, but it needs at least 380"). Each page
//! sits in this wrapper: it reports no minimum width of its own, and gives the page
//! at least the page's minimum. The page overflows during the animation; the
//! island clips it.

use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Fit;

    #[glib::object_subclass]
    impl ObjectSubclass for Fit {
        const NAME: &'static str = "NirikaraFit";
        type Type = super::Fit;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Fit {
        fn dispose(&self) {
            if let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Fit {
        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let Some(child) = self.obj().first_child() else { return (0, 0, -1, -1) };
            match orientation {
                gtk::Orientation::Horizontal => {
                    let (_, nat, _, _) = child.measure(orientation, for_size);
                    (0, nat, -1, -1)
                }
                _ => {
                    let width = if for_size < 0 { for_size } else { for_size.max(child.measure(gtk::Orientation::Horizontal, -1).0) };
                    child.measure(orientation, width)
                }
            }
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            if let Some(child) = self.obj().first_child() {
                let min_width = child.measure(gtk::Orientation::Horizontal, -1).0;
                let width = width.max(min_width);
                let min_height = child.measure(gtk::Orientation::Vertical, width).0;
                child.allocate(width, height.max(min_height), baseline, None);
            }
        }
    }
}

glib::wrapper! {
    pub struct Fit(ObjectSubclass<imp::Fit>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Fit {
    pub fn new(child: &impl IsA<gtk::Widget>) -> Self {
        let this: Self = glib::Object::new();
        child.set_parent(&this);
        this
    }
}
