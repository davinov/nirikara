//! BlueZ pairing agent. BlueZ asks it about pairings the shell starts (it uses the
//! caller's agent), and, once it is the default agent, about pairings other devices
//! start. Those get a prompt only while a Bluetooth page is open.

use super::{Bluetooth, Prompt};
use gtk::gio;
use gtk::glib::{self, Variant};
use gtk::prelude::*;
use std::rc::Weak;

const PATH: &str = "/dev/nirikara/Shell/BluetoothAgent";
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
    let id = conn
        .register_object(PATH, &info)
        .method_call(move |_, sender, _, _, method, args, call| match bt.upgrade() {
            // BlueZ's bus policy already lets only root call an agent. Check it anyway.
            Some(bt) if sender.is_some() && sender == bt.bluez().as_deref() => handle(&bt, method, &args, call),
            Some(_) => call.return_dbus_error("org.freedesktop.DBus.Error.AccessDenied", "not BlueZ"),
            None => call.return_dbus_error(REJECTED, "shell is closing"),
        })
        .build()?;
    // When the module stops: BlueZ forgets the agent, and the object goes away.
    let c = conn.clone();
    nirikara_core::on_drop(move || {
        let path = glib::variant::ObjectPath::try_from(PATH.to_string()).expect("valid path");
        c.call(
            Some("org.bluez"),
            "/org/bluez",
            "org.bluez.AgentManager1",
            "UnregisterAgent",
            Some(&(path,).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            -1,
            gio::Cancellable::NONE,
            |_| {},
        );
        let _ = c.unregister_object(id);
    });
    // KeyboardDisplay: we can show a code and also type one. With DisplayYesNo,
    // BlueZ never asks us to type the passkey that a display-only device shows.
    conn.call_future(
        Some("org.bluez"),
        "/org/bluez",
        "org.bluez.AgentManager1",
        "RegisterAgent",
        Some(
            &(glib::variant::ObjectPath::try_from(PATH.to_string()).expect("valid path"), "KeyboardDisplay")
                .to_variant(),
        ),
        None,
        gio::DBusCallFlags::NONE,
        -1,
    )
    .await
    .map(|_| ())
}

/// Makes the agent BlueZ's default, so other devices' pairing requests reach it.
pub async fn request_default(conn: &gio::DBusConnection) {
    let path = glib::variant::ObjectPath::try_from(PATH.to_string()).expect("valid path");
    let args = (path,).to_variant();
    let call = conn.call_future(
        Some("org.bluez"),
        "/org/bluez",
        "org.bluez.AgentManager1",
        "RequestDefaultAgent",
        Some(&args),
        None,
        gio::DBusCallFlags::NONE,
        -1,
    );
    if let Err(e) = call.await {
        eprintln!("bluetooth: default agent: {e}");
    }
}

fn handle(bt: &Bluetooth, method: &str, args: &Variant, call: gio::DBusMethodInvocation) {
    let device = args.try_child_value(0).and_then(|v| v.str().map(str::to_string)).unwrap_or_default();
    let pairing = bt.pairing.get();
    // Another device asks while a page is open and nothing else is pairing.
    let asks = matches!(
        method,
        "RequestConfirmation"
            | "RequestAuthorization"
            | "DisplayPasskey"
            | "DisplayPinCode"
            | "RequestPinCode"
            | "RequestPasskey"
    );
    let incoming = asks && pairing.is_none() && bt.visible();
    if incoming {
        bt.begin_incoming(&device);
    }
    // Only the device being paired: anything else is refused.
    let ours = incoming || pairing.as_ref().is_some_and(|p| p.path == device);
    let from_them = incoming || pairing.is_some_and(|p| p.incoming);
    match method {
        "Release" => call.return_value(None),
        "Cancel" => {
            bt.answer(false);
            if bt.pairing.get().is_some_and(|p| p.incoming) {
                bt.pairing.set(None);
            }
            call.return_value(None);
        }
        // They started it: the user must allow it.
        "RequestAuthorization" if ours && from_them => bt.ask(Prompt::Allow(bt.device_name(&device)), call),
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
        // Old devices: the user types the code (often 0000, or one from the manual).
        "RequestPinCode" if ours => bt.ask(Prompt::Pin(bt.device_name(&device)), call),
        "RequestPasskey" if ours => bt.ask(Prompt::Passkey(bt.device_name(&device)), call),
        "RequestConfirmation" if ours => {
            let key: u32 = args.child_get(1);
            bt.ask(Prompt::Confirm(format!("{key:06}")), call);
        }
        // The user chose this device in the shell: that is the authorization.
        "RequestAuthorization" if ours => call.return_value(None),
        // A paired device asks to use a service (audio, input…): the user paired it.
        "AuthorizeService" if bt.state.get().devices.iter().any(|d| d.path == device && d.paired) || ours => {
            call.return_value(None)
        }
        _ => call.return_dbus_error(REJECTED, "not supported"),
    }
}

pub fn cancel(call: gio::DBusMethodInvocation) {
    call.return_dbus_error(CANCELED, "canceled by the user");
}
