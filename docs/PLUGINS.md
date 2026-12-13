# Plugins

A plugin is a module that the shell loads from files. You can add one without
rebuilding the shell. Plugins are loaded with [libpeas](https://gitlab.gnome.org/GNOME/libpeas).

## Install a plugin

Each plugin is a folder with a `.plugin` file and its library. The shell looks in:

1. the folders in `$NIRI_GTK_SHELL_PLUGINS` (separated by `:`), for development;
2. `~/.local/share/niri-gtk-shell/plugins/`;
3. `/usr/lib/niri-gtk-shell/plugins/`.

For example, the System Updates plugin of this repository:

```sh
cargo build --release -p niri-gtk-shell-plugin-updates
mkdir -p ~/.local/share/niri-gtk-shell/plugins/updates
cp plugins/updates/updates.plugin target/release/libupdates.so ~/.local/share/niri-gtk-shell/plugins/updates/
```

This repository has two plugins:

| Plugin | What it does | Needs |
|---|---|---|
| `plugins/updates` | An island badge with the number of pending updates | `checkupdates` (pacman-contrib) |
| `plugins/kdeconnect` | Your phone's battery in the island, and a tile that rings it | `kdeconnectd`, with a paired phone |

Restart the shell to find a new plugin. Each plugin is a module: it shows in
Settings > Modules, and turns on and off at once, like a built-in
module. Its id is `plugin.<name>`, for `[modules] disabled` in the config.

## How it works

- At start, the shell reads every `.plugin` file. Nothing is loaded yet.
- When a plugin's module starts, libpeas loads its library and calls its
  `peas_register_types` function. The plugin registers one GObject type per
  extension point it implements.
- The shell creates one object per extension point. The object lives while the
  plugin is on: start a service in `constructed`, and stop it in `dispose`.
- For each screen, the shell asks the object for a new widget (`create`).
- When the plugin turns off, the shell drops the objects and their widgets. The
  library stays loaded: GLib cannot unload its types.

## The API

The API is a set of GObject interfaces with a plain C layout. The shell
registers them when it starts; a plugin finds them by name. So a plugin links
nothing from the shell, and does not need the shell's compiler or crate versions.

The API version is `1`. A plugin's `.plugin` file says which version it uses; the
shell skips a plugin made for another version.

```ini
[Plugin]
Module=updates
Name=System Updates
Description=A badge with the number of pending updates
X-Niri-Shell-API=1
```

`Module` is the library's name: `updates` loads `libupdates.so`, next to the
`.plugin` file. `Name` and `Description` show on the plugin's page in the settings
app.

### Extension points

Each one is an interface with one method:

```c
GtkWidget *(*create) (GObject *self);  /* a new widget, transfer full */
```

| Interface | Where the widget goes |
|---|---|
| `NiriShellStatusIcon` | In the island, next to the network, sound and battery icons. Hide it (`visible = FALSE`) when there is nothing to show. |
| `NiriShellQuickTile` | In quick settings, with the other tiles. |
| `NiriShellGalleryKnobs` | Gallery only: rows in the Hardware tab that set the plugin's fake state (an `AdwExpanderRow` fits). Created once. |

`create` is called once per screen, so keep the state in the object, and let
each widget follow it (bind its properties).

For a tile, the `niri-gtk-shell-plugin` crate has a `Tile` helper that builds the
same widgets as the shell's own tiles, so it gets the same style. From C, build a
`GtkBox` with the `tile` class, holding a `GtkButton` with an icon, a `heading`
label and a `subtitle` label; add the `active` class when the tile is on.

## Write a plugin in Rust

Make a `cdylib` crate that depends on `niri-gtk-shell-plugin` and `gtk4`:

```toml
[lib]
name = "hello"
crate-type = ["cdylib"]

[dependencies]
gtk = { package = "gtk4", version = "0.11" }
niri-gtk-shell-plugin = { path = "…/crates/plugin" }
```

Then a GObject type that implements `Extension`, and the entry point:

```rust
use gtk::glib::{self, subclass::prelude::*};
use gtk::prelude::*;
use niri_gtk_shell_plugin::{Extension, Point, implement};

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Hello;

    #[glib::object_subclass]
    impl ObjectSubclass for Hello {
        const NAME: &'static str = "HelloStatusIcon"; // unique in the process
        type Type = super::Hello;
    }

    impl ObjectImpl for Hello {}
}

glib::wrapper! { pub struct Hello(ObjectSubclass<imp::Hello>); }

impl Extension for Hello {
    fn create(&self) -> gtk::Widget {
        gtk::Image::from_icon_name("face-smile-symbolic").upcast()
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn peas_register_types(module: *mut std::ffi::c_void) {
    unsafe { implement::<Hello>(module, Point::StatusIcon) };
}
```

One type can implement several points: call `implement` once per point. Then
the shell creates one object per point. `plugins/updates` is a full example,
with a service that runs every hour. `plugins/kdeconnect` shows a status icon
and a tile that share one state, which follows a D-Bus service.

## Write a plugin in C

Implement the interface on your type, then register it:

```c
typedef struct {
  GTypeInterface parent;
  GtkWidget *(*create) (GObject *self);
} NiriShellIface;

static void
icon_iface_init (NiriShellIface *iface)
{
  iface->create = hello_create;  /* returns g_object_ref_sink (gtk_image_new_…) */
}

G_MODULE_EXPORT void
peas_register_types (PeasObjectModule *module)
{
  GType iface = g_type_from_name ("NiriShellStatusIcon");
  /* add the interface to your type (G_IMPLEMENT_INTERFACE with iface), then: */
  peas_object_module_register_extension_type (module, iface, HELLO_TYPE);
}
```

## The gallery

The gallery loads plugins too, so you can see them in every state. There, a
plugin must not touch the system: `niri_gtk_shell_plugin::is_gallery()` is
true (from C: the `NIRI_GTK_SHELL_GALLERY` environment variable is set). Show
fake data instead of starting your service, and add a `NiriShellGalleryKnobs`
extension whose rows change that data. Both plugins of this repository do it.

## Rules

- A plugin runs inside the shell. Never block the main thread: use async I/O,
  `gio::Subprocess`, or a thread. If a plugin blocks, the island freezes; if it
  crashes, the shell restarts.
- GObject type names are global: prefix yours with the plugin's name.
- In the gallery, run no service (see above).
- Follow the shell's look: symbolic icons, and the same spacing as the other
  icons and tiles.

## Not done yet

- Python and JavaScript plugins: libpeas can load them, but the interfaces have
  no typelib yet, so their languages cannot see them.
- More extension points: island pages, clock badges, settings rows, gallery stories.
