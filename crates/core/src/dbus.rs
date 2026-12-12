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
pub fn on_props_changed(proxy: &gio::DBusProxy, f: impl Fn(&gio::DBusProxy) + 'static) {
    proxy.connect_local("g-properties-changed", false, move |args| {
        f(&args[0].get().expect("signal sender is the proxy"));
        None
    });
}
