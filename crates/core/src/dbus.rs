//! Small helpers over GIO's D-Bus proxies.

use gtk::gio;
use gtk::glib::{self, Variant};
use gtk::prelude::*;

pub async fn proxy(bus: gio::BusType, name: &str, path: &str, iface: &str) -> Result<gio::DBusProxy, glib::Error> {
    if crate::is_fake() {
        return Err(glib::Error::new(gio::IOErrorEnum::NotSupported, "fake mode"));
    }
    gio::DBusProxy::for_bus_future(bus, gio::DBusProxyFlags::NONE, None, name, path, iface).await
}

pub fn prop<T: FromVariant>(proxy: &gio::DBusProxy, name: &str) -> Option<T> {
    proxy.cached_property(name)?.get()
}

/// Sets a property through `org.freedesktop.DBus.Properties.Set`.
pub async fn set_prop(proxy: &gio::DBusProxy, name: &str, value: Variant) -> Result<(), glib::Error> {
    let args = (proxy.interface_name().as_str(), name, value).to_variant();
    proxy
        .call_future("org.freedesktop.DBus.Properties.Set", Some(&args), gio::DBusCallFlags::NONE, -1)
        .await
        .map(|_| ())
}

/// Calls a method and logs any error.
pub async fn call(proxy: &gio::DBusProxy, method: &str, args: Option<Variant>) {
    if let Err(e) = proxy.call_future(method, args.as_ref(), gio::DBusCallFlags::NONE, -1).await {
        eprintln!("{method}: {e}");
    }
}

/// Calls `f` when the proxy's cached properties change (main thread only).
/// It stops when the current scope ends.
pub fn on_props_changed(proxy: &gio::DBusProxy, f: impl Fn(&gio::DBusProxy) + 'static) {
    let id = proxy.connect_local("g-properties-changed", false, move |args| {
        f(&args[0].get().expect("signal sender is the proxy"));
        None
    });
    disconnect_on_drop(proxy, id);
}

/// A handler can hold its own proxy, and so keep it alive: cut it when the module stops.
fn disconnect_on_drop(proxy: &gio::DBusProxy, id: glib::SignalHandlerId) {
    let proxy = proxy.downgrade();
    crate::on_drop(move || {
        if let Some(p) = proxy.upgrade() {
            p.disconnect(id);
        }
    });
}

/// Calls `f` with the parameters of each `signal` the proxy receives.
/// It stops when the current scope ends.
pub fn on_signal(proxy: &gio::DBusProxy, signal: &'static str, f: impl Fn(Variant) + 'static) {
    let id = proxy.connect_local("g-signal", false, move |args| {
        if args[2].get::<String>().is_ok_and(|name| name == signal) {
            f(args[3].get().expect("signal parameters are a variant"));
        }
        None
    });
    disconnect_on_drop(proxy, id);
}
