//! Bluetooth sub-page: paired devices (click to connect or disconnect), and the
//! devices found while the page is open (click to pair).

use super::{Bluetooth, BluetoothState, Device, Pairing, Prompt};
use adw::prelude::*;
use niri_shell_core::widgets;
use std::rc::Rc;

pub fn page(bt: &Rc<Bluetooth>, back: impl Fn() + 'static) -> gtk::Box {
    let bt = bt.clone();
    let switch = gtk::Switch::builder().valign(gtk::Align::Center).build();
    let b = bt.clone();
    switch.connect_state_set(move |_, on| {
        if on != b.state.get().powered {
            b.set_powered(on);
        }
        gtk::glib::Propagation::Proceed
    });
    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    page.append(&widgets::header("Bluetooth", back, Some(switch.upcast_ref())));

    let visible_as = gtk::Label::builder().css_classes(["dim-label", "caption"]).xalign(0.0).wrap(true).build();
    page.append(&visible_as);
    let prompt = prompt_box(&bt);
    page.append(&prompt.root);

    let mine = list();
    let others = list();
    let spinner = gtk::Spinner::builder().spinning(true).build();
    let others_title = gtk::Box::builder().spacing(8).margin_top(4).build();
    others_title.append(&gtk::Label::builder().label("Other Devices").css_classes(["heading"]).xalign(0.0).build());
    others_title.append(&spinner);
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    content.append(&mine);
    content.append(&others_title);
    content.append(&others);
    page.append(
        &gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(360)
            .child(&content)
            .build(),
    );

    // Scan while the page shows; stop, and drop a pairing, when it closes.
    let b = bt.clone();
    page.connect_map(move |_| b.scan(true));
    let b = bt.clone();
    page.connect_unmap(move |_| {
        b.cancel_pairing();
        b.scan(false);
    });

    let redraw = {
        let (bt, mine, others) = (bt.clone(), mine.clone(), others.clone());
        let (title, spinner) = (others_title.clone(), spinner.clone());
        move |s: &BluetoothState, pairing: &Option<Pairing>| {
            mine.remove_all();
            others.remove_all();
            for d in &s.devices {
                match d.paired {
                    true => mine.append(&paired_row(&bt, d)),
                    false => others.append(&other_row(&bt, d, pairing)),
                }
            }
            mine.set_visible(s.powered && s.devices.iter().any(|d| d.paired));
            let found = s.devices.iter().any(|d| !d.paired);
            title.set_visible(s.powered);
            spinner.set_visible(s.discovering);
            others.set_visible(s.powered && found);
        }
    };
    let (r, p) = (redraw.clone(), bt.pairing.clone());
    bt.state.clone().subscribe(move |s| {
        switch.set_active(s.powered);
        visible_as.set_visible(s.powered && s.discoverable);
        visible_as.set_label(&format!("Visible to other devices as “{}”", s.name));
        r(s, &p.get());
    });
    let st = bt.state.clone();
    bt.pairing.clone().subscribe(move |p| {
        redraw(&st.get(), p);
        prompt.show(p.as_ref().and_then(|p| p.prompt.as_ref()));
    });
    page
}

fn list() -> gtk::ListBox {
    gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build()
}

fn row(d: &Device, subtitle: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(gtk::glib::markup_escape_text(&d.name))
        .subtitle(subtitle)
        .activatable(true)
        .build();
    row.add_prefix(&gtk::Image::from_icon_name(&d.icon));
    row
}

fn paired_row(bt: &Rc<Bluetooth>, d: &Device) -> adw::ActionRow {
    let row = row(d, if d.connected { "Connected" } else { "" });
    // Two clicks to forget: the first one turns the button into "Forget".
    let forget = gtk::Button::builder()
        .icon_name("user-trash-symbolic")
        .tooltip_text("Forget Device")
        .valign(gtk::Align::Center)
        .css_classes(["flat", "circular"])
        .build();
    let (b, path) = (bt.clone(), d.path.clone());
    forget.connect_clicked(move |button| {
        if button.has_css_class("destructive-action") {
            return b.forget(&path);
        }
        button.set_label("Forget");
        button.remove_css_class("circular");
        button.remove_css_class("flat");
        button.add_css_class("destructive-action");
    });
    row.add_suffix(&forget);
    let (bt, path, connected) = (bt.clone(), d.path.clone(), d.connected);
    row.connect_activated(move |_| bt.set_connected(&path, !connected));
    row
}

fn other_row(bt: &Rc<Bluetooth>, d: &Device, pairing: &Option<Pairing>) -> adw::ActionRow {
    let this = pairing.as_ref().filter(|p| p.path == d.path);
    let subtitle = match this {
        Some(p) if p.failed => "Pairing failed",
        Some(_) => "Pairing…",
        None => "",
    };
    let row = row(d, subtitle);
    // One pairing at a time; a failed one can be tried again.
    row.set_sensitive(pairing.as_ref().is_none_or(|p| p.failed));
    let (bt, path) = (bt.clone(), d.path.clone());
    row.connect_activated(move |_| bt.pair(&path));
    row
}

/// The code to check or to type, above the lists.
struct PromptBox {
    root: gtk::Box,
    text: gtk::Label,
    code: gtk::Label,
    confirm: gtk::Button,
}

fn prompt_box(bt: &Rc<Bluetooth>) -> PromptBox {
    let text = gtk::Label::builder().wrap(true).xalign(0.0).build();
    let code = gtk::Label::builder().css_classes(["title-1", "numeric"]).selectable(true).build();
    let cancel = gtk::Button::builder().label("Cancel").hexpand(true).build();
    let confirm = gtk::Button::builder().label("Pair").css_classes(["suggested-action"]).hexpand(true).build();
    let buttons = gtk::Box::builder().spacing(8).homogeneous(true).build();
    buttons.append(&cancel);
    buttons.append(&confirm);
    let root = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .css_classes(["card"])
        .visible(false)
        .build();
    for w in [text.upcast_ref::<gtk::Widget>(), code.upcast_ref(), buttons.upcast_ref()] {
        w.set_margin_start(12);
        w.set_margin_end(12);
    }
    text.set_margin_top(12);
    buttons.set_margin_bottom(12);
    root.append(&text);
    root.append(&code);
    root.append(&buttons);
    let b = bt.clone();
    cancel.connect_clicked(move |_| b.cancel_pairing());
    let b = bt.clone();
    confirm.connect_clicked(move |_| b.answer(true));
    PromptBox { root, text, code, confirm }
}

impl PromptBox {
    fn show(&self, prompt: Option<&Prompt>) {
        self.root.set_visible(prompt.is_some());
        let (text, code, ask) = match prompt {
            Some(Prompt::Confirm(c)) => ("Check that the device shows this code:".into(), c.as_str(), true),
            Some(Prompt::Type(c)) => ("Type this code on the device, then press Enter:".into(), c.as_str(), false),
            Some(Prompt::Allow(name)) => (format!("{name} wants to pair with this computer."), "", true),
            None => return,
        };
        self.text.set_label(&text);
        self.code.set_label(code);
        self.code.set_visible(!code.is_empty());
        self.confirm.set_visible(ask);
    }
}
