//! Bluetooth sub-page: paired devices (click to connect or disconnect), and the
//! devices found while the page is open (click to pair).

use super::{Bluetooth, BluetoothState, Device, Pairing, Prompt};
use adw::prelude::*;
use nirikara_core::widgets;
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
    if let Some(level) = d.battery {
        row.add_suffix(&battery(level));
    }
    // Two clicks to forget: the first one turns the button into "Forget".
    let forget = gtk::Button::builder()
        .icon_name("user-trash-symbolic")
        .tooltip_text("Forget Device")
        .valign(gtk::Align::Center)
        .css_classes(["flat", "circular"])
        .build();
    nirikara_core::widgets::name(&forget, "Forget Device");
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

/// A battery icon and the level, like the laptop's battery in quick settings.
fn battery(level: u8) -> gtk::Box {
    let text = format!("{level} %");
    let b = gtk::Box::builder().spacing(4).valign(gtk::Align::Center).css_classes(["dim-label"]).build();
    b.append(&gtk::Image::from_icon_name(&crate::battery::icon_name(level.into(), false)));
    b.append(&gtk::Label::builder().label(&text).css_classes(["numeric"]).build());
    b.set_tooltip_text(Some(&format!("Battery {text}")));
    b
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
    /// For the code the device asks for.
    entry: gtk::Entry,
    confirm: gtk::Button,
}

fn prompt_box(bt: &Rc<Bluetooth>) -> PromptBox {
    let text = gtk::Label::builder().wrap(true).xalign(0.0).build();
    let code = gtk::Label::builder().css_classes(["title-1", "numeric"]).selectable(true).build();
    let entry = gtk::Entry::builder().xalign(0.5).css_classes(["title-2", "numeric"]).build();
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
    for w in [text.upcast_ref::<gtk::Widget>(), code.upcast_ref(), entry.upcast_ref(), buttons.upcast_ref()] {
        w.set_margin_start(12);
        w.set_margin_end(12);
    }
    text.set_margin_top(12);
    buttons.set_margin_bottom(12);
    root.append(&text);
    root.append(&code);
    root.append(&entry);
    root.append(&buttons);
    let b = bt.clone();
    cancel.connect_clicked(move |_| b.cancel_pairing());
    let (b, e) = (bt.clone(), entry.clone());
    confirm.connect_clicked(move |_| match WidgetExt::is_visible(&e) {
        true => b.enter(&e.text()),
        false => b.answer(true),
    });
    // Pair only with a valid code.
    let (b, c) = (bt.clone(), confirm.clone());
    entry.connect_changed(move |e| {
        let prompt = b.pairing.get().and_then(|p| p.prompt);
        c.set_sensitive(prompt.is_some_and(|p| p.reply(&e.text()).is_some()));
    });
    let b = bt.clone();
    entry.connect_activate(move |e| b.enter(&e.text()));
    PromptBox { root, text, code, entry, confirm }
}

impl PromptBox {
    fn show(&self, prompt: Option<&Prompt>) {
        self.root.set_visible(prompt.is_some());
        let (text, code, ask) = match prompt {
            Some(Prompt::Confirm(c)) => ("Check that the device shows this code:".into(), c.as_str(), true),
            Some(Prompt::Type(c)) => ("Type this code on the device, then press Enter:".into(), c.as_str(), false),
            Some(Prompt::Allow(name)) => (format!("{name} wants to pair with this computer."), "", true),
            Some(Prompt::Pin(name)) => (format!("Enter the PIN code for {name}:"), "", true),
            Some(Prompt::Passkey(name)) => (format!("Enter the 6-digit code for {name}:"), "", true),
            None => return,
        };
        self.text.set_label(&text);
        self.code.set_label(code);
        self.code.set_visible(!code.is_empty());
        self.confirm.set_visible(ask);
        let typed = matches!(prompt, Some(Prompt::Pin(_) | Prompt::Passkey(_)));
        // With an entry: off until the code is valid.
        self.confirm.set_sensitive(!typed);
        self.entry.set_visible(typed);
        if typed {
            let digits = matches!(prompt, Some(Prompt::Passkey(_)));
            self.entry.set_max_length(if digits { 6 } else { 16 });
            self.entry.set_placeholder_text(Some(if digits { "6 digits" } else { "Often 0000 or 1234" }));
            self.entry.set_input_purpose(if digits { gtk::InputPurpose::Digits } else { gtk::InputPurpose::FreeForm });
            self.entry.set_text("");
            self.entry.grab_focus();
        }
    }
}
