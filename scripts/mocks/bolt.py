"""A small boltd for scripts/headless.sh: --mock scripts/mocks/bolt.py

Plug in a device that waits for approval:
  gdbus call --system -d org.freedesktop.bolt -o /org/freedesktop/bolt
      -m org.freedesktop.bolt1.Mock.AddDevice dock "Thunderbolt 4 Dock" Lenovo
Unplug it: -m org.freedesktop.bolt1.Mock.RemoveDevice dock
"""

import dbus

BUS_NAME = "org.freedesktop.bolt"
MAIN_OBJ = "/org/freedesktop/bolt"
MAIN_IFACE = "org.freedesktop.bolt1.Manager"
SYSTEM_BUS = True

DEVICE_IFACE = "org.freedesktop.bolt1.Device"
MOCK = "org.freedesktop.bolt1.Mock"
DEVICES = "/org/freedesktop/bolt/devices/"


def path(uid):
    return DEVICES + uid.replace("-", "_")


def load(mock, parameters):
    mock.AddProperties(
        MAIN_IFACE,
        {"Version": dbus.UInt32(1), "Probing": False, "DefaultPolicy": "auto", "SecurityLevel": "user", "AuthMode": "enabled"},
    )
    mock.AddMethods(
        MAIN_IFACE,
        [
            ("ListDevices", "", "ao", f"ret = [dbus.ObjectPath(p) for p in objects if p.startswith('{DEVICES}')]"),
            (
                "EnrollDevice",
                "sss",
                "o",
                f"p = '{DEVICES}' + args[0].replace('-', '_')\n"
                f"objects[p].UpdateProperties('{DEVICE_IFACE}', "
                "{'Stored': True, 'Policy': args[1], 'Status': 'authorized'})\n"
                "ret = dbus.ObjectPath(p)",
            ),
        ],
    )


@dbus.service.method(MOCK, in_signature="sss", out_signature="")
def AddDevice(self, uid, name, vendor):
    p = path(uid)
    props = {
        "Uid": uid,
        "Name": name,
        "Vendor": vendor,
        "Type": "peripheral",
        "Status": "connected",
        "Stored": False,
        "Policy": "default",
        "Label": "",
    }
    self.AddObject(
        p, DEVICE_IFACE, props, [("Authorize", "s", "", f"self.UpdateProperties('{DEVICE_IFACE}', {{'Status': 'authorized'}})")]
    )
    self.EmitSignal(MAIN_IFACE, "DeviceAdded", "o", [dbus.ObjectPath(p)])


@dbus.service.method(MOCK, in_signature="s", out_signature="")
def RemoveDevice(self, uid):
    p = path(uid)
    self.RemoveObject(p)
    self.EmitSignal(MAIN_IFACE, "DeviceRemoved", "o", [dbus.ObjectPath(p)])
