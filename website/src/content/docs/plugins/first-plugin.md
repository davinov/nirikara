---
title: Your first plugin
description: Build a small plugin step by step, and run it in a nested session.
sidebar:
  order: 2
---

This page builds **Hello**: a smile in the island that opens a page with a
greeting. The name in the greeting is an option, set in the settings app.
It uses three of the five [extension points](../api/#extension-points).

You need a clone of the nirikara repository and a Rust toolchain.

## 1. Make the crate

Put the plugin in the repository's `plugins/` folder, in a folder named like
the plugin: `plugins/hello/`. Debug builds of the shell load every plugin found
there, so you need no install step while you work on it.

```toml title="plugins/hello/Cargo.toml"
[package]
name = "nirikara-plugin-hello"
version = "0.1.0"
edition = "2024"

[lib]
name = "hello"
crate-type = ["cdylib"]

[dependencies]
gtk = { package = "gtk4", version = "0.11" }
adw = { package = "libadwaita", version = "0.9", features = ["v1_2"] }
nirikara-plugin = { path = "../../crates/plugin" }
```

The crate is a `cdylib`: a C library that the shell loads at run time. Its
`name` gives the file name, `libhello.so`.

## 2. Describe it

```ini title="plugins/hello/hello.plugin"
[Plugin]
Module=hello
Name=Hello
Icon=face-smile-symbolic
Description=A smile in the island, and a page that greets you
X-Niri-Shell-API=2
```

- `Module` is the library's name, without `lib` and `.so`.
- `Name`, `Icon` and `Description` show in the settings app. `Icon` is a
  symbolic icon from the theme, or an SVG file next to the `.plugin` file.
- `X-Niri-Shell-API` is the API version. The shell skips plugins made for
  another version.

## 3. Write the code

All the code goes in `plugins/hello/src/lib.rs`. Start with the imports and two
helpers:

```rust title="plugins/hello/src/lib.rs"
use adw::prelude::*;
use gtk::gio;
use gtk::glib::{self, subclass::prelude::*};
use nirikara_plugin::{Extension, Point, implement, options};

/// The plugin's module name: its `[plugins.hello]` table, and its page's action.
const MODULE: &str = "hello";

/// Opens the island page, or closes it when it is open.
fn toggle_page() {
    if let Some(shell) = gio::Application::default() {
        shell.activate_action("plugin.hello", None);
    }
}

/// The "Name" option, or a default.
fn name() -> String {
    options::get(MODULE, "name").unwrap_or_else(|| "friend".into())
}
```

### The status icon

Each extension point is a GObject type that implements `Extension`. Its
`create` method returns a new widget. The shell calls it once per screen.

```rust
// The status icon: a smile in the island. A click opens the page.
mod icon_imp {
    use super::*;

    #[derive(Default)]
    pub struct HelloIcon;

    #[glib::object_subclass]
    impl ObjectSubclass for HelloIcon {
        const NAME: &'static str = "HelloIcon";
        type Type = super::HelloIcon;
    }

    impl ObjectImpl for HelloIcon {}
}

glib::wrapper! { pub struct HelloIcon(ObjectSubclass<icon_imp::HelloIcon>); }

impl Extension for HelloIcon {
    fn create(&self) -> gtk::Widget {
        gtk::Image::from_icon_name("face-smile-symbolic").upcast()
    }
}
```

A status icon that has an island page opens it on click. The shell does that:
the icon needs no click handler.

### The island page

The page uses the `island-page` and `panel` style classes, like the shell's
own pages. The **Close** button activates the page's action, `plugin.hello`,
which closes the page.

`options::watch` calls `update` when the config file changes, so the
greeting follows the option at once. The object keeps the watchers: they stop
when the plugin turns off and the shell drops the object.

```rust
// The island page: a greeting, and a button that closes the page.
mod page_imp {
    use super::*;

    #[derive(Default)]
    pub struct HelloPage {
        /// Watches the config file while the plugin is on: one per screen's page.
        pub monitors: std::cell::RefCell<Vec<gio::FileMonitor>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for HelloPage {
        const NAME: &'static str = "HelloPage";
        type Type = super::HelloPage;
    }

    impl ObjectImpl for HelloPage {}
}

glib::wrapper! { pub struct HelloPage(ObjectSubclass<page_imp::HelloPage>); }

impl Extension for HelloPage {
    fn create(&self) -> gtk::Widget {
        let page = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .css_classes(["island-page", "panel"])
            .build();
        let greeting = gtk::Label::builder().css_classes(["title-2"]).build();
        let close = gtk::Button::builder().label("Close").css_classes(["pill"]).halign(gtk::Align::Center).build();
        close.connect_clicked(|_| toggle_page());
        page.append(&greeting);
        page.append(&close);

        // Show the name now, and again when the option changes.
        let update = move || greeting.set_label(&format!("Hello, {}!", name()));
        update();
        self.imp().monitors.borrow_mut().extend(options::watch(update));
        page.upcast()
    }
}
```

### The option

`Prefs` is the plugin's page in the settings app: an `AdwPreferencesPage`. It
runs in the settings app, not in the shell, so it only reads and writes the option.

```rust
// The option, on the plugin's page in the settings app.
mod prefs_imp {
    use super::*;

    #[derive(Default)]
    pub struct HelloPrefs;

    #[glib::object_subclass]
    impl ObjectSubclass for HelloPrefs {
        const NAME: &'static str = "HelloPrefs";
        type Type = super::HelloPrefs;
    }

    impl ObjectImpl for HelloPrefs {}
}

glib::wrapper! { pub struct HelloPrefs(ObjectSubclass<prefs_imp::HelloPrefs>); }

impl Extension for HelloPrefs {
    fn create(&self) -> gtk::Widget {
        let row = adw::EntryRow::builder().title("Name").show_apply_button(true).text(name()).build();
        row.connect_apply(|r| options::set(MODULE, "name", r.text().trim()));
        let group = adw::PreferencesGroup::builder().title("Options").build();
        group.add(&row);
        let page = adw::PreferencesPage::new();
        page.add(&group);
        page.upcast()
    }
}
```

The option lands in the shell's config file:

```toml title="~/.config/nirikara/config.toml"
[plugins.hello]
name = "Ana"
```

### Register the types

libpeas calls `peas_register_types` when it loads the library. Call
`implement` once per extension point:

```rust
/// libpeas calls it when it loads the plugin.
///
/// # Safety
/// Called by libpeas only, with its module.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn peas_register_types(module: *mut std::ffi::c_void) {
    unsafe {
        implement::<HelloIcon>(module, Point::StatusIcon);
        implement::<HelloPage>(module, Point::IslandPage);
        implement::<HelloPrefs>(module, Point::Prefs);
    }
}
```

## 4. Run it

```sh
scripts/nested.sh
```

The script builds the whole workspace, your plugin included, and starts the
shell in a niri window. A smile shows in the island; click it to open the page.

To change the name, open the settings (<kbd>Alt</kbd>+<kbd>,</kbd> in the nested
session), then **Modules > Hello**.

:::tip
Debug messages from your plugin (`eprintln!`) go to the terminal that runs
`scripts/nested.sh`.
:::

## 5. Install it

Build it in release mode, and copy the two files to your plugin folder:

```sh
cargo build --release -p nirikara-plugin-hello
mkdir -p ~/.local/share/nirikara/plugins/hello
cp plugins/hello/hello.plugin target/release/libhello.so ~/.local/share/nirikara/plugins/hello/
```

Then restart the shell:

```sh
systemctl --user restart nirikara
```

## Outside the repository

A plugin can live in its own repository. Depend on the `nirikara-plugin` crate
by path or by git, and point `$NIRIKARA_PLUGINS` to a folder that holds your
`.plugin` file and your library. The shell only checks that the API version
matches: your plugin does not need the same compiler or crate versions as the
shell.

## Next steps

- Add a `QuickTile`: the `Tile` helper builds one like the shell's own.
- Add `GalleryKnobs`, and show fake data in the gallery.
- Read the plugins that come with nirikara: `plugins/updates` runs a
  command every hour; `plugins/kdeconnect` follows a D-Bus service;
  `plugins/aiusage` runs a library on a thread of its own.
- See the [API reference](../api/) for every extension point and helper.
