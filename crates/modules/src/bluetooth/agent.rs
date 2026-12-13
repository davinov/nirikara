//! BlueZ pairing agent. It is registered, but not as the default agent, so BlueZ
//! only asks it about pairings the shell starts (it uses the caller's agent).

use super::{Bluetooth, Prompt};
use gtk::gio;
use gtk::glib::{self, Variant};
use gtk::prelude::*;
use std::rc::Weak;

const PATH: &str = "/dev/nirigtk/Shell/BluetoothAgent";
const REJECTED: &str = "org.bluez.Error.Rejected";
const CANCELED: &str = "org.bluez.Error.Canceled";

const XML: &str = r#"<node><interface name="org.bluez.Agent1">
  <method name="Release"/>
  <method name="RequestPinCode"><arg type="o" direction="in"/><arg type="s" direction="out"/></method>
  <method name="DisplayPinCode"><arg type="o" direction="in"/><arg type="s" direction="in"/></method>
  <method name="RequestPasskey"><arg type="o" direction="in"/><arg type="u" direction="out"/></method>
  <method name="DisplayPasskey"><arg type="o" direction="in"/><arg type="u" direction="in"/><arg type="q" direction="in"/></method>
  <method name="RequestConfirmation"><arg type="o" direction="in"/><arg type="u" direction="in"/></method>
  <method name="RequestAuthorization"><arg type="o" direction="in"/></method>
  <method name="AuthorizeService"><arg type="o" direction="in"/><arg type="s" direction="in"/></method>
  <method name="Cancel"/>
</interface></node>"#;

/// Exports the agent on `conn` and registers it with BlueZ.
pub async fn register(conn: &gio::DBusConnection, bt: Weak<Bluetooth>) -> Result<(), glib::Error> {
    let info = gio::DBusNodeInfo::for_xml(XML)?.lookup_interface("org.bluez.Agent1").expect("in the XML");
    conn.register_object(PATH, &info)
        .method_call(move |_, _, _, _, method, args, call| match bt.upgrade() {
            Some(bt) => handle(&bt, method, &args, call),
            None => call.return_dbus_error(REJECTED, "shell is closing"),
        })
        .build()?;
    conn.call_future(
        Some("org.bluez"),
        "/org/bluez",
        "org.bluez.AgentManager1",
        "RegisterAgent",
        Some(
            &(glib::variant::ObjectPath::try_from(PATH.to_string()).expect("valid path"), "DisplayYesNo").to_variant(),
        ),
        None,
        gio::DBusCallFlags::NONE,
        -1,
    )
    .await
    .map(|_| ())
}

fn handle(bt: &Bluetooth, method: &str, args: &Variant, call: gio::DBusMethodInvocation) {
    let device = args.try_child_value(0).and_then(|v| v.str().map(str::to_string)).unwrap_or_default();
    // Only the device the shell is pairing: anything else is refused.
    let ours = bt.pairing.get().is_some_and(|p| p.path == device);
    match method {
        "Release" => call.return_value(None),
        "Cancel" => {
            bt.answer(false);
            call.return_value(None);
        }
        "DisplayPinCode" if ours => {
            let pin: String = args.child_get(1);
            bt.show_prompt(Prompt::Type(pin));
            call.return_value(None);
        }
        "DisplayPasskey" if ours => {
            let key: u32 = args.child_get(1);
            bt.show_prompt(Prompt::Type(format!("{key:06}")));
            call.return_value(None);
        }
        "RequestConfirmation" if ours => {
            let key: u32 = args.child_get(1);
            bt.ask(Prompt::Confirm(format!("{key:06}")), call);
        }
        // The user chose this device in the shell: that is the authorization.
        "RequestAuthorization" | "AuthorizeService" if ours => call.return_value(None),
        // shortcut: no PIN or passkey entry (old devices that need a typed code); pair those with bluetoothctl.
        _ => call.return_dbus_error(REJECTED, "not supported"),
    }
}

pub fn cancel(call: gio::DBusMethodInvocation) {
    call.return_dbus_error(CANCELED, "canceled by the user");
}
