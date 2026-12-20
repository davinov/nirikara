//! Background tab, generative mode: the pattern or a custom shader, the light and dark colors, a few presets, the speed and the swirl.

use super::generative::MAX_COLORS;
use super::prefs::hex;
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use nirikara_config::{Generative, Pattern};
use nirikara_core::prefs::{Edit, set, spin_row, switch_row};
use std::cell::RefCell;
use std::rc::Rc;

/// Each preset: a palette for light style, and one for dark style.
const PRESETS: &[(&str, [&[&str]; 2])] = &[
    (
        "Amber",
        [
            &["#f8c825", "#f77f0c", "#e3242b", "#c051c8", "#3d82e0"],
            &["#c64fcf", "#d51a25", "#2a3fb5", "#6a2ca0", "#2f6ee0"],
        ],
    ),
    (
        "Lagoon",
        [
            &["#0b3d91", "#1f7a8c", "#4fd1c5", "#2b6cb0", "#9be7ff"],
            &["#06213f", "#0b3d91", "#12606e", "#1f7a8c", "#0a2a4a"],
        ],
    ),
    (
        "Moss",
        [
            &["#95d5b2", "#52b788", "#e9c46a", "#40916c", "#d8f3dc"],
            &["#081c15", "#1b4332", "#2d6a4f", "#40916c", "#52796f"],
        ],
    ),
    // Blues, like GNOME's default wallpapers.
    (
        "Night",
        [
            &["#a8c8f0", "#3584e4", "#62a0ea", "#1a5fb4", "#dce6f5"],
            &["#0b1a3a", "#1a5fb4", "#12305f", "#3584e4", "#241f31"],
        ],
    ),
    (
        "Indigo",
        [
            &["#b8a6f0", "#8f5bd8", "#dc8add", "#7c6ee6", "#e6dcfa"],
            &["#2e1a6b", "#5b3fd6", "#8f5bd8", "#3a2a9e", "#c061cb"],
        ],
    ),
    // Pride flags.
    (
        "Pride",
        [
            &["#e40303", "#ff8c00", "#ffed00", "#008026", "#004dff", "#750787"],
            &["#b00202", "#cc6f00", "#ccbd00", "#006620", "#003ecc", "#5c0569"],
        ],
    ),
    (
        "Progress",
        [
            &[
                "#ffffff", "#f5a9b8", "#5bcefa", "#613915", "#000000", "#e40303", "#ff8c00", "#ffed00", "#008026",
                "#004dff", "#750787",
            ],
            &[
                "#d9d9d9", "#c4879a", "#49a5c8", "#4d2d10", "#000000", "#b00202", "#cc6f00", "#ccbd00", "#006620",
                "#003ecc", "#5c0569",
            ],
        ],
    ),
    // The colors of a few distributions.
    (
        "Arch",
        [
            &["#1793d1", "#4fb5e6", "#0e6a9c", "#bfe3f5", "#2b6f99"],
            &["#0b1824", "#1793d1", "#0f4c6e", "#1c2530", "#0e6a9c"],
        ],
    ),
    (
        "Debian",
        [
            &["#d70a53", "#f06292", "#a80030", "#fbd3e1", "#c2185b"],
            &["#2a000d", "#a80030", "#d70a53", "#1c060c", "#6b0f2e"],
        ],
    ),
    (
        "Fedora",
        [
            &["#51a2da", "#3c6eb4", "#294172", "#b6daf2", "#79b4e3"],
            &["#0b1730", "#294172", "#3c6eb4", "#51a2da", "#13234a"],
        ],
    ),
    (
        "Ubuntu",
        [
            &["#e95420", "#f6a26b", "#77216f", "#c34113", "#fbd7c4"],
            &["#2c001e", "#5e2750", "#77216f", "#e95420", "#3b0a2e"],
        ],
    ),
];
const MIN_COLORS: usize = 2;

type Palette = Rc<RefCell<Vec<String>>>;

/// A row of color buttons, with − and + to remove or add one. `changed` runs after each edit.
fn palette_row(title: &str, colors: &Palette, changed: Rc<dyn Fn()>) -> (adw::ActionRow, Rc<dyn Fn()>) {
    let swatches = gtk::Box::builder().spacing(6).valign(gtk::Align::Center).build();
    let row = adw::ActionRow::builder().title(title).build();
    row.add_suffix(&swatches);
    let colors = colors.clone();
    let show = Rc::new(move || {
        nirikara_core::widgets::clear(&swatches);
        let list = colors.borrow().clone();
        // 6 colors a line, so 12 still fit the page.
        let grid = gtk::Grid::builder().column_spacing(6).row_spacing(6).valign(gtk::Align::Center).build();
        swatches.append(&grid);
        for (i, c) in list.iter().enumerate() {
            let button = gtk::ColorDialogButton::builder()
                .dialog(&gtk::ColorDialog::builder().with_alpha(false).build())
                .rgba(&gdk::RGBA::parse(c.as_str()).unwrap_or(gdk::RGBA::BLACK))
                .build();
            let (colors, changed) = (colors.clone(), changed.clone());
            button.connect_rgba_notify(move |b| {
                if let Some(slot) = colors.borrow_mut().get_mut(i) {
                    *slot = hex(&b.rgba());
                }
                changed();
            });
            grid.attach(&button, (i % 6) as i32, (i / 6) as i32, 1, 1);
        }
        let less = gtk::Button::builder().icon_name("list-remove-symbolic").tooltip_text("One Color Less").build();
        let more = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text("One Color More").build();
        nirikara_core::widgets::name(&less, "One Color Less");
        nirikara_core::widgets::name(&more, "One Color More");
        for b in [&less, &more] {
            b.add_css_class("flat");
            b.add_css_class("circular");
            swatches.append(b);
        }
        less.set_sensitive(list.len() > MIN_COLORS);
        more.set_sensitive(list.len() < MAX_COLORS);
        let (c, ch) = (colors.clone(), changed.clone());
        less.connect_clicked(move |_| {
            c.borrow_mut().pop();
            ch();
        });
        let (c, ch) = (colors.clone(), changed.clone());
        more.connect_clicked(move |_| {
            let last = c.borrow().last().cloned().unwrap_or_else(|| "#808080".into());
            c.borrow_mut().push(last);
            ch();
        });
    });
    (row, show)
}

pub fn group(g: &Generative, e: &Edit) -> adw::PreferencesGroup {
    let light: Palette = Rc::new(RefCell::new(g.colors.clone()));
    let dark: Palette = Rc::new(RefCell::new(g.colors_dark.clone()));
    let save = set(e, |c, (light, dark): (Vec<String>, Vec<String>)| {
        c.background.generative.colors = light;
        c.background.generative.colors_dark = dark;
    });

    let mut names: Vec<&str> = PRESETS.iter().map(|(n, _)| *n).collect();
    names.push("Custom");
    let preset = adw::ComboRow::builder().title("Preset").model(&gtk::StringList::new(&names)).build();
    // Selects the preset both palettes match, or Custom.
    let match_preset = {
        let (light, dark, preset) = (light.clone(), dark.clone(), preset.clone());
        move || {
            let same = |p: &[&str], c: &Palette| p.iter().eq(c.borrow().iter());
            let index =
                PRESETS.iter().position(|(_, [l, d])| same(l, &light) && same(d, &dark)).unwrap_or(PRESETS.len());
            if preset.selected() as usize != index {
                preset.set_selected(index as u32);
            }
        }
    };

    // The rows redraw themselves after an edit, so they are wired through a cell.
    type Show = Rc<dyn Fn()>;
    let shows: Rc<RefCell<Vec<Show>>> = Rc::default();
    let changed: Show = {
        let (light, dark, shows, m) = (light.clone(), dark.clone(), shows.clone(), match_preset.clone());
        Rc::new(move || {
            save((light.borrow().clone(), dark.borrow().clone()));
            for f in shows.borrow().clone() {
                f();
            }
            m();
        })
    };
    let (light_row, show_light) = palette_row("Colors", &light, changed.clone());
    let (dark_row, show_dark) = palette_row("Dark Colors", &dark, changed.clone());
    dark_row.set_subtitle("When dark style is on");
    shows.replace(vec![show_light.clone(), show_dark.clone()]);
    show_light();
    show_dark();
    match_preset();

    preset.connect_selected_notify(move |r| {
        let Some((_, [l, d])) = PRESETS.get(r.selected() as usize) else { return };
        let to_vec = |p: &[&str]| p.iter().map(|c| c.to_string()).collect::<Vec<_>>();
        if *light.borrow() != to_vec(l) || *dark.borrow() != to_vec(d) {
            light.replace(to_vec(l));
            dark.replace(to_vec(d));
            changed();
        }
    });

    const PATTERNS: [(Pattern, &str); 4] = [
        (Pattern::Fold, "Fold"),
        (Pattern::Glass, "Glass Hexagons"),
        (Pattern::Stripes, "Stripes"),
        (Pattern::Custom, "Custom Shader"),
    ];
    let pattern = adw::ComboRow::builder()
        .title("Pattern")
        .model(&gtk::StringList::new(&PATTERNS.map(|(_, n)| n)))
        .selected(PATTERNS.iter().position(|(p, _)| *p == g.pattern).unwrap_or(0) as u32)
        .build();
    let on_pattern = set(e, |c, p: Pattern| c.background.generative.pattern = p);

    let speed = spin_row("Speed", 0.0, 5.0, 0.25, g.speed, set(e, |c, v: f64| c.background.generative.speed = v));
    speed.set_subtitle("0 stands still");
    speed.set_digits(2);
    let swirl = spin_row("Swirl", 0.0, 2.0, 0.1, g.swirl, set(e, |c, v: f64| c.background.generative.swirl = v));
    swirl.set_digits(1);
    let hexagons = spin_row(
        "Hexagons",
        3.0,
        7.0,
        1.0,
        g.hexagons as f64,
        set(e, |c, v: f64| c.background.generative.hexagons = v as u32),
    );
    let size = spin_row("Size", 0.5, 1.5, 0.1, g.size, set(e, |c, v: f64| c.background.generative.size = v));
    size.set_subtitle("Of the hexagons");
    size.set_digits(1);

    let horizontal = switch_row(
        "Horizontal",
        g.horizontal,
        set(e, |c, on: bool| c.background.generative.horizontal = on),
    );
    horizontal.set_subtitle("The stripes go across");

    let shader = shader_row(&g.shader, e);

    // Each pattern shows only its own rows. Stripes stay straight, so they have
    // no swirl. Swirl says what it bends.
    let show_pattern = {
        let (swirl, hexagons, size, horizontal, shader) =
            (swirl.clone(), hexagons.clone(), size.clone(), horizontal.clone(), shader.clone());
        move |p: Pattern| {
            let glass = p == Pattern::Glass;
            hexagons.set_visible(glass);
            size.set_visible(glass);
            horizontal.set_visible(p == Pattern::Stripes);
            swirl.set_visible(p != Pattern::Stripes);
            shader.set_visible(p == Pattern::Custom);
            swirl.set_subtitle(if glass {
                "How much the colors behind the glass bend; 0 is flat"
            } else {
                "How much the colors and the fold bend; 0 is flat"
            });
        }
    };
    show_pattern(g.pattern);
    pattern.connect_selected_notify(move |r| {
        let p = PATTERNS[r.selected() as usize].0;
        show_pattern(p);
        on_pattern(p);
    });

    let group = adw::PreferencesGroup::builder()
        .title("Generative")
        .description("Soft colors that drift slowly, with a fold, glass hexagons or stripes over them")
        .build();
    for w in [
        pattern.upcast_ref::<gtk::Widget>(),
        shader.upcast_ref(),
        preset.upcast_ref(),
        light_row.upcast_ref(),
        dark_row.upcast_ref(),
        speed.upcast_ref(),
        swirl.upcast_ref(),
        hexagons.upcast_ref(),
        size.upcast_ref(),
        horizontal.upcast_ref(),
    ] {
        group.add(w);
    }
    group
}

/// The custom shader file, with a button to choose it.
fn shader_row(path: &str, e: &Edit) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title("Shader").build();
    let show = {
        let row = row.clone();
        move |path: &str| {
            let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string());
            row.set_subtitle(&glib::markup_escape_text(name.as_deref().unwrap_or("None: the fold")));
        }
    };
    show(path);
    let choose = gtk::Button::builder().label("Choose…").valign(gtk::Align::Center).build();
    row.add_suffix(&choose);
    let on = Rc::new(set(e, |c, path: String| c.background.generative.shader = path));
    choose.connect_clicked(move |button| {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("GLSL Fragment Shaders"));
        for p in ["*.frag", "*.glsl", "*.fs"] {
            filter.add_pattern(p);
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder().title("Choose a Shader").filters(&filters).build();
        let (show, on) = (show.clone(), on.clone());
        let parent = button.root().and_downcast::<gtk::Window>();
        dialog.open(parent.as_ref(), gio::Cancellable::NONE, move |result| {
            if let Some(path) = result.ok().and_then(|f| f.path()) {
                let path = path.to_string_lossy().to_string();
                on(path.clone());
                show(&path);
            }
        });
    });
    row
}
