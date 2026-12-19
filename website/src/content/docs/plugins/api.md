---
title: API reference
description: The extension points, the Rust helpers, and the rules a plugin follows.
sidebar:
  order: 3
---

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
Icon=software-update-available-symbolic
Description=A badge with the number of pending updates
X-Niri-Shell-API=1
```

`Module` is the library's name: `updates` loads `libupdates.so`, next to the
`.plugin` file. Use only letters and digits: it also names the page's action
(`plugin.updates`), and an action name cannot hold `_`. `Name` and `Description` show on the plugin's page in the settings
app. `Icon` shows next to the name, as for the shell's own modules: a symbolic
icon from the theme, or the name of an SVG file next to the `.plugin` file
(`ai-slop-symbolic` for `ai-slop-symbolic.svg`). The shell adds the plugin's
folder to the icon theme, so the plugin's own widgets can use that name too.
Without it, the plugin gets a generic add-on icon.

### Extension points

Each one is an interface with one method:

```c
GtkWidget *(*create) (GObject *self);  /* a new widget, transfer full */
```

| Interface | Where the widget goes |
|---|---|
| `NirikaraStatusIcon` | In the island, between the clock and the network, sound and battery icons. Hide it (`visible = FALSE`) when there is nothing to show. A click opens the plugin's island page when it has one; otherwise the widget handles its own clicks. |
| `NirikaraLeftWingItem` | In the shared wing of the top-left corner. The wing shows while one of its items is visible: hide the widget when there is nothing to show. The widget handles its own clicks. |
| `NirikaraRightWingItem` | The same, in the top-right wing, after the tray. |
| `NirikaraIslandPage` | A page in the island, opened by a click on the plugin's status icon. Give it the `island-page` and `panel` style classes. The shell's own pages are 340 to 380 px wide. It is also an app action named `plugin.<module>`: activate it again to close the page (after launching an app, for example). |
| `NirikaraQuickTile` | In quick settings, with the other tiles. |
| `NirikaraCalendarItem` | Under the calendar, on the island's calendar page, below the day's events. It fits a 300 px column. Libadwaita's `card` class fits it. Its gallery story is the calendar page, under the plugin's name. |
| `NirikaraGalleryKnobs` | Gallery only: rows in the Hardware tab that set the plugin's fake state (an `AdwExpanderRow` fits). Created once. |
| `NirikaraPrefs` | The plugin's page in the settings app: an `AdwPreferencesPage`, with the groups and rows the plugin wants. The app adds the plugin's description on top. It is created in the settings app, not in the shell: its object must not start the plugin's service. |

`create` is called once per screen, so keep the state in the object, and let
each widget follow it (bind its properties).

For a tile, the `nirikara-plugin` crate has a `Tile` helper that builds the
same widgets as the shell's own tiles, so it gets the same style. From C, build a
`GtkBox` with the `tile` class, holding a `GtkButton` with an icon, a `heading`
label and a `caption dim-label` label. When the tile is on, add libadwaita's
`suggested-action` class to the button.

## Options

A plugin's options live in the shell's config file, in its own table:

```toml
[plugins.kdeconnect]
island = "low"
```

In Rust, `nirikara_plugin::options` reads and writes them: `get(module, key)`,
`set(module, key, value)`, and `watch(f)`, which calls `f` when the file changes.
The `NirikaraPrefs` row calls `set`; the shell's copy of the plugin `watch`es and
`get`s. In the gallery they go to a file in the session's runtime folder instead,
so the gallery never changes the real config.

## Rust helpers

The `nirikara-plugin` crate holds everything a Rust plugin needs. See
[Your first plugin](../first-plugin/) for a full example.

| Item | What it does |
|---|---|
| `Extension` | The trait each extension type implements: `fn create(&self) -> gtk::Widget`. |
| `implement::<T>(module, point)` | Registers `T` for an extension point. Call it from `peas_register_types`, once per point. |
| `Point` | The extension points: `StatusIcon`, `LeftWingItem`, `RightWingItem`, `IslandPage`, `QuickTile`, `CalendarItem`, `GalleryKnobs`, `Prefs`. |
| `is_gallery()` | True in the gallery: show fake data, and run no service. |
| `Tile::new(icon, title)` | A quick-settings tile built like the shell's own. When it is on, add the `suggested-action` class to `button`. Set `subtitle`. |
| `options::get(module, key)` | Reads an option from `[plugins.<module>]`. |
| `options::value(module, key)` | Reads an option as a TOML value: a list, a table… Turn it into your own types with `try_into` (serde). |
| `options::set(module, key, value)` | Writes an option: text, or any TOML value. The settings app calls it, from the `Prefs` row. Use the `toml` crate that `nirikara_plugin` re-exports. |
| `options::watch(f)` | Calls `f` when the config file changes. Keep the returned monitor while the plugin is on. |
| `launch::app(&app_info)` | Starts an app in its own systemd scope, like GNOME does. |
| `launch::command(&argv)` | Starts a command in its own scope. |

Start apps and commands with `launch`. A child of the shell would otherwise
stay in the shell's service: restarting the shell would close it, and its
memory would count as the shell's.

## Write a plugin in C

Implement the interface on your type, then register it:

```c
typedef struct {
  GTypeInterface parent;
  GtkWidget *(*create) (GObject *self);
} NirikaraIface;

static void
icon_iface_init (NirikaraIface *iface)
{
  iface->create = hello_create;  /* returns g_object_ref_sink (gtk_image_new_…) */
}

G_MODULE_EXPORT void
peas_register_types (PeasObjectModule *module)
{
  GType iface = g_type_from_name ("NirikaraStatusIcon");
  /* add the interface to your type (G_IMPLEMENT_INTERFACE with iface), then: */
  peas_object_module_register_extension_type (module, iface, HELLO_TYPE);
}
```

## The gallery

The gallery loads plugins too, so you can see them in every state. There, a
plugin must not touch the system: `nirikara_plugin::is_gallery()` is
true (from C: the `NIRIKARA_GALLERY` environment variable is set). Show
fake data instead of starting your service, and add a `NirikaraGalleryKnobs`
extension whose rows change that data. The plugins of this repository do it.
A plugin's island page gets its own story in the gallery's list, under the
plugin's name.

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
- More extension points, for example badges on the clock, or wings.
