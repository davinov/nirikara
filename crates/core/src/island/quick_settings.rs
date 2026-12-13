//! Quick settings: a header, sliders and toggle tiles, all from the
//! modules, with the modules' sub-pages (Wi-Fi, Bluetooth…) beside it.

use crate::widgets::fit::Fit;
use crate::module::Ctx;
use gtk::prelude::*;
use std::rc::Rc;

pub fn build(ctx: &Ctx) -> gtk::Stack {
    let reg = ctx.shell.registry();
    let root = gtk::Stack::builder()
        .css_classes(["island-page", "panel"])
        .width_request(380)
        .vhomogeneous(false)
        .interpolate_size(true)
        .transition_type(gtk::StackTransitionType::SlideLeftRight)
        .build();
    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).build();

    // Header: battery on the left, round buttons on the right.
    let header = gtk::Box::builder().spacing(8).build();
    reg.quick_header.iter().for_each(|make| header.append(&make(ctx)));
    header.append(&gtk::Box::builder().hexpand(true).build());
    reg.quick_buttons.iter().for_each(|make| header.append(&make(ctx)));
    page.append(&header);

    reg.quick_sliders.iter().for_each(|make| page.append(&make(ctx)));

    // Tiles, two per row. Visible ones are placed again whenever one shows or hides.
    let grid = gtk::Grid::builder().column_spacing(10).row_spacing(10).column_homogeneous(true).row_homogeneous(true).build();
    let tiles: Vec<gtk::Widget> = reg.quick_tiles.iter().map(|make| make(ctx)).collect();
    let layout = Rc::new({
        let (grid, tiles) = (grid.clone(), tiles.clone());
        move || {
            for t in &tiles {
                if t.parent().is_some() {
                    grid.remove(t);
                }
            }
            for (i, t) in tiles.iter().filter(|t| t.get_visible()).enumerate() {
                grid.attach(t, (i % 2) as i32, (i / 2) as i32, 1, 1);
            }
        }
    });
    layout();
    for t in &tiles {
        let layout = layout.clone();
        t.connect_visible_notify(move |_| layout());
    }
    page.append(&grid);

    root.add_named(&Fit::new(&page), Some("main"));
    for (name, make) in &reg.quick_pages {
        root.add_named(&Fit::new(&make(ctx)), Some(name));
    }
    root
}
