//! The About page, like GNOME Settings' About: the shell's icon and version,
//! the desktop it runs on, its files, and a System Details dialog whose text
//! can be copied into a bug report.

use crate::binds;
use adw::prelude::*;
use gtk::{gio, glib};
use nirikara_core::Module;
use nirikara_core::prefs::group;
use std::path::Path;

const ICON: &str = "dev.nirikara.Shell";

/// A title and its value. Empty values are not shown.
type Info = (&'static str, String);

pub fn page(config_file: &str, modules: &[Module], disabled: &[String]) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    page.add(&header());

    let niri = niri_version();
    let enabled: Vec<&str> = modules.iter().map(|m| m.id).filter(|id| !disabled.iter().any(|d| d == id)).collect();
    let software = software(&niri, &enabled.join(", "));
    let details = adw::ActionRow::builder().title("System Details").activatable(true).build();
    details.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    details.connect_activated(move |row| details_dialog(row, &software));
    let desktop =
        [info("Device Name", &glib::host_name()), info("niri", &niri), info("Windowing System", windowing_system())];
    let mut rows: Vec<&gtk::Widget> = desktop.iter().map(|r| r.upcast_ref()).collect();
    rows.push(details.upcast_ref());
    page.add(&group("Desktop", None, &rows));

    let libraries = [info("GTK", &gtk_version()), info("libadwaita", &adw_version())];
    let rows: Vec<&gtk::Widget> = libraries.iter().map(|r| r.upcast_ref()).collect();
    page.add(&group("Libraries", None, &rows));

    let files = [
        file_row("Config File", Path::new(config_file)),
        file_row("Keyboard Shortcuts", &binds::path()),
        file_row("niri Rules", &binds::niri_dir().join("nirikara.kdl")),
        file_row("Plugins", &nirikara_modules::plugins::user_dir()),
    ];
    let rows: Vec<&gtk::Widget> = files.iter().map(|r| r.upcast_ref()).collect();
    page.add(&group("Files", None, &rows));
    page.add(&group("Project", None, &[info("License", env!("CARGO_PKG_LICENSE")).upcast_ref()]));
    page
}

/// The shell's icon. install.sh installs it; a debug build also finds it in the repo.
fn icon() -> gtk::Image {
    #[cfg(debug_assertions)]
    if let Some(display) = gtk::gdk::Display::default() {
        let theme = gtk::IconTheme::for_display(&display);
        if !theme.has_icon(ICON) {
            theme.add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/../../contrib/icons"));
        }
    }
    gtk::Image::builder().icon_name(ICON).pixel_size(128).css_classes(["icon-dropshadow"]).build()
}

/// The page's top: the icon, name, version and what it is, centered.
fn header() -> adw::PreferencesGroup {
    let name = gtk::Label::builder().label("nirikara").css_classes(["title-1"]).build();
    let version = gtk::Label::builder()
        .label(format!("Version {}", env!("CARGO_PKG_VERSION")))
        .css_classes(["dim-label"])
        .build();
    let what = gtk::Label::builder()
        .label("A discreet desktop shell for niri, with a dynamic island.")
        .wrap(true)
        .justify(gtk::Justification::Center)
        .margin_top(6)
        .build();
    let header =
        gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).margin_top(12).margin_bottom(12).build();
    for w in [icon().upcast::<gtk::Widget>(), name.upcast(), version.upcast(), what.upcast()] {
        header.append(&w);
    }
    let g = adw::PreferencesGroup::new();
    g.add(&header);
    g
}

/// A row with a value on the right, which can be selected and copied.
fn info(title: &str, value: &str) -> adw::ActionRow {
    let label =
        gtk::Label::builder().label(value).selectable(true).wrap(true).xalign(1.0).css_classes(["dim-label"]).build();
    let row = adw::ActionRow::builder().title(title).build();
    row.add_suffix(&label);
    row
}

/// A file or folder, with its path. It opens when it exists.
fn file_row(title: &str, path: &Path) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle(glib::markup_escape_text(&path.display().to_string()))
        .subtitle_selectable(true)
        .build();
    // The gallery's config file is not on disk.
    if path.is_absolute() && path.exists() {
        row.add_suffix(&gtk::Image::from_icon_name("adw-external-link-symbolic"));
        row.set_activatable(true);
        let file = gio::File::for_path(path);
        row.connect_activated(move |row| {
            let window = row.root().and_downcast::<gtk::Window>();
            gtk::FileLauncher::new(Some(&file)).launch(window.as_ref(), gio::Cancellable::NONE, |r| {
                if let Err(e) = r {
                    eprintln!("cannot open the file: {e}");
                }
            });
        });
    }
    row
}

/// The dialog's Software group, and the copied text's first lines.
fn software(niri: &str, modules: &str) -> Vec<Info> {
    vec![
        ("nirikara", env!("CARGO_PKG_VERSION").into()),
        ("niri", niri.into()),
        ("GTK", gtk_version()),
        ("libadwaita", adw_version()),
        ("Windowing System", windowing_system().into()),
        ("OS Name", glib::os_info("PRETTY_NAME").map(String::from).unwrap_or_default()),
        ("OS Type", format!("{}-bit", usize::BITS)),
        ("Kernel", read("/proc/sys/kernel/osrelease").map(|v| format!("Linux {v}")).unwrap_or_default()),
        ("Firmware Version", read("/sys/class/dmi/id/bios_version").unwrap_or_default()),
        ("Modules", modules.into()),
    ]
}

/// Read when the dialog opens: the GPU's name needs the window's surface.
fn hardware(surface: Option<&gtk::gdk::Surface>) -> Vec<Info> {
    let size = |bytes: u64| glib::format_size_full(bytes, glib::FormatSizeFlags::IEC_UNITS).to_string();
    let disk = gio::File::for_path("/")
        .query_filesystem_info("filesystem::size", gio::Cancellable::NONE)
        .map(|i| i.attribute_uint64("filesystem::size"))
        .unwrap_or(0);
    vec![
        ("Hardware Model", model(read("/sys/class/dmi/id/sys_vendor"), read("/sys/class/dmi/id/product_name"))),
        ("Memory", read("/proc/meminfo").and_then(|m| mem_total(&m)).map(size).unwrap_or_default()),
        ("Processor", read("/proc/cpuinfo").and_then(|c| processor(&c)).unwrap_or_default()),
        ("Graphics", surface.and_then(nirikara_modules::gpu_name).map(|g| gpu(&g)).unwrap_or_default()),
        ("System Disk", if disk > 0 { size(disk) } else { String::new() }),
    ]
}

/// The details, as GNOME shows them: a dialog with a copy button.
fn details_dialog(parent: &adw::ActionRow, software: &[Info]) {
    let surface = parent.native().and_then(|n| n.surface());
    let sections = [("Hardware", hardware(surface.as_ref())), ("Software", software.to_vec())];

    let page = adw::PreferencesPage::new();
    for (title, items) in &sections {
        let rows: Vec<adw::ActionRow> = items.iter().filter(|(_, v)| !v.is_empty()).map(|(t, v)| info(t, v)).collect();
        let refs: Vec<&gtk::Widget> = rows.iter().map(|r| r.upcast_ref()).collect();
        page.add(&group(title, None, &refs));
    }
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&page));

    let copy = gtk::Button::builder().icon_name("edit-copy-symbolic").tooltip_text("Copy Details").build();
    let text = details_text(&sections);
    let t = toasts.clone();
    copy.connect_clicked(move |b| {
        b.clipboard().set_text(&text);
        t.add_toast(adw::Toast::new("Details copied"));
    });
    let header = adw::HeaderBar::new();
    header.pack_start(&copy);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&toasts));
    let dialog =
        adw::Dialog::builder().title("System Details").content_width(520).content_height(640).child(&view).build();
    dialog.present(Some(parent));
}

/// Plain text for a bug report: one "Title: value" line each, empty ones left out.
fn details_text(sections: &[(&str, Vec<Info>)]) -> String {
    sections
        .iter()
        .flat_map(|(_, items)| items)
        .filter(|(_, v)| !v.is_empty())
        .map(|(t, v)| format!("{t}: {v}\n"))
        .collect()
}

fn niri_version() -> String {
    std::process::Command::new("niri")
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_start_matches("niri ").to_string())
        .unwrap_or_else(|| "Not found".into())
}

fn gtk_version() -> String {
    format!("{}.{}.{}", gtk::major_version(), gtk::minor_version(), gtk::micro_version())
}

fn adw_version() -> String {
    format!("{}.{}.{}", adw::major_version(), adw::minor_version(), adw::micro_version())
}

fn windowing_system() -> &'static str {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() { "Wayland" } else { "X11" }
}

/// A file's text, trimmed. `None` when it is missing or empty.
fn read(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// "Vendor Product", without the vendor twice.
fn model(vendor: Option<String>, product: Option<String>) -> String {
    match (vendor, product) {
        (Some(v), Some(p)) if p.starts_with(&v) => p,
        (Some(v), Some(p)) => format!("{v} {p}"),
        (v, p) => v.or(p).unwrap_or_default(),
    }
}

/// Total memory in bytes, from /proc/meminfo.
fn mem_total(meminfo: &str) -> Option<u64> {
    let kb = meminfo
        .lines()
        .find_map(|l| l.strip_prefix("MemTotal:"))?
        .trim()
        .strip_suffix("kB")?
        .trim()
        .parse::<u64>()
        .ok()?;
    Some(kb * 1024)
}

/// "Name × threads", like GNOME, from /proc/cpuinfo.
fn processor(cpuinfo: &str) -> Option<String> {
    let name = cpuinfo.lines().find_map(|l| l.strip_prefix("model name"))?.split_once(':')?.1.trim();
    let threads = cpuinfo.lines().filter(|l| l.starts_with("processor")).count();
    Some(if threads > 1 { format!("{name} × {threads}") } else { name.to_string() })
}

/// The GL renderer without the driver details in parentheses.
fn gpu(renderer: &str) -> String {
    renderer.split(" (").next().unwrap_or(renderer).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_proc_files() {
        let cpu =
            "processor\t: 0\nmodel name\t: AMD Ryzen 7 7840U\n\nprocessor\t: 1\nmodel name\t: AMD Ryzen 7 7840U\n";
        assert_eq!(processor(cpu).as_deref(), Some("AMD Ryzen 7 7840U × 2"));
        assert_eq!(processor("processor : 0\n"), None);
        assert_eq!(mem_total("MemTotal:       16000 kB\nMemFree: 1 kB\n"), Some(16_000 * 1024));
        assert_eq!(mem_total("MemFree: 1 kB\n"), None);
    }

    #[test]
    fn names_hardware() {
        let s = |v: &str| Some(v.to_string());
        assert_eq!(model(s("LENOVO"), s("21K5")), "LENOVO 21K5");
        assert_eq!(model(s("Framework"), s("Framework Laptop 13")), "Framework Laptop 13");
        assert_eq!(model(None, s("Laptop")), "Laptop");
        assert_eq!(gpu("AMD Radeon 780M Graphics (radeonsi, gfx1103_r1, LLVM 19.1.7)"), "AMD Radeon 780M Graphics");
    }

    #[test]
    fn copied_text_skips_empty_values() {
        let sections = [("Software", vec![("niri", "25.11".into()), ("Firmware Version", String::new())])];
        assert_eq!(details_text(&sections), "niri: 25.11\n");
    }
}
