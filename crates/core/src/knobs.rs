//! Gallery knobs: rows that change the fake data while a story runs.
//! A hardware section is an expander: its switch adds or removes the part
//! ("a desktop with no battery"), and its rows set the part's state.

use crate::Observable;
use adw::prelude::*;
use std::rc::Rc;

/// Rebuilds a fake state from the rows. Each row calls it on change.
pub type Apply = Rc<dyn Fn()>;

pub fn switch(title: &str, active: bool, f: impl Fn(bool) + 'static) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder().title(title).active(active).build();
    row.connect_active_notify(move |r| f(r.is_active()));
    row
}

pub fn spin(title: &str, min: f64, max: f64, step: f64, value: f64, f: impl Fn(f64) + 'static) -> adw::SpinRow {
    let row = adw::SpinRow::with_range(min, max, step);
    row.set_title(title);
    row.set_value(value);
    row.connect_value_notify(move |r| f(r.value()));
    row
}

pub fn section(title: &str) -> adw::ExpanderRow {
    adw::ExpanderRow::builder().title(title).show_enable_switch(true).enable_expansion(true).build()
}

pub fn switch_row(title: &str, active: bool) -> adw::SwitchRow {
    adw::SwitchRow::builder().title(title).active(active).build()
}

pub fn spin_row(title: &str, max: f64, step: f64, value: f64) -> adw::SpinRow {
    let row = adw::SpinRow::with_range(0.0, max, step);
    row.set_title(title);
    row.set_digits(if step < 1.0 { 2 } else { 0 });
    row.set_value(value);
    row
}

pub fn on_enable(row: &adw::ExpanderRow, f: &Apply) {
    let f = f.clone();
    row.connect_enable_expansion_notify(move |_| f());
}

pub fn on_switch(row: &adw::SwitchRow, f: &Apply) {
    let f = f.clone();
    row.connect_active_notify(move |_| f());
}

pub fn on_spin(row: &adw::SpinRow, f: &Apply) {
    let f = f.clone();
    row.connect_value_notify(move |_| f());
}

/// Ties a hardware section to `state`: off sets `None`, on sets `Some(read())`.
/// Call the returned [`Apply`] when a row changes. When the shell changes `state`
/// (a tile, a page), `write` puts the new value back in the rows.
pub fn bind<T: Clone + PartialEq + 'static>(
    row: &adw::ExpanderRow,
    state: &Rc<Observable<Option<T>>>,
    read: impl Fn() -> T + 'static,
    write: impl Fn(&T) + 'static,
) -> Apply {
    let (r, st) = (row.clone(), state.clone());
    let apply: Apply = Rc::new(move || st.update(r.enables_expansion().then(&read)));
    on_enable(row, &apply);
    state.subscribe(move |v| {
        if let Some(v) = v {
            write(v);
        }
    });
    apply
}
