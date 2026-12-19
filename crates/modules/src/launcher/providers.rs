//! GNOME search providers (`org.gnome.Shell.SearchProvider2`): other apps
//! search their own data (files, settings, a calculator…) for the launcher.
//! Each one is described by an `.ini` file in `gnome-shell/search-providers`.

use crate::notifications::icon_from_data;
use gtk::gio;
use gtk::glib::{self, Variant};
use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

const IFACE: &str = "org.gnome.Shell.SearchProvider2";
const GROUP: &str = "Shell Search Provider";
/// Results shown for each provider, as in GNOME.
pub const MAX_RESULTS: usize = 5;
/// A provider that takes longer is left out of this query.
const TIMEOUT_MS: i32 = 3000;

/// One result, ready to show.
pub struct Meta {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: Option<gio::Icon>,
}

enum Source {
    Bus {
        name: String,
        path: String,
    },
    /// Gallery: results made up from the terms.
    Fake(fn(&[String]) -> Vec<Meta>),
}

/// A provider that is installed, turned on or not.
pub struct Info {
    /// The app's desktop id: GNOME's settings name providers by it.
    pub id: String,
    /// The provider's app: its name and icon head its group.
    pub name: String,
    pub icon: Option<gio::Icon>,
    /// Off until the user turns it on.
    pub default_disabled: bool,
    source: Source,
}

pub struct Provider {
    pub name: String,
    pub icon: Option<gio::Icon>,
    source: Source,
    /// The last terms and their result ids, for a sub-search.
    last: RefCell<Option<(Vec<String>, Vec<String>)>>,
}

const SCHEMA: &str = "org.gnome.desktop.search-providers";

/// GNOME's search settings, or `None` when the schema is missing. In fake
/// mode they stay in memory: the gallery never writes to dconf.
pub fn settings() -> Option<gio::Settings> {
    gio::SettingsSchemaSource::default()?.lookup(SCHEMA, true)?;
    if !nirikara_core::is_fake() {
        return Some(gio::Settings::new(SCHEMA));
    }
    thread_local! {
        static MEMORY: gio::Settings = gio::Settings::with_backend(SCHEMA, &gio::memory_settings_backend_new());
    }
    Some(MEMORY.with(|s| s.clone()))
}

/// GNOME's choices for search providers, made in GNOME Settings > Search
/// or in the launcher's settings.
#[derive(Default)]
pub struct Choices {
    /// No provider at all.
    pub off: bool,
    disabled: Vec<String>,
    /// Providers that are off by default, turned on.
    enabled: Vec<String>,
    /// Desktop ids, first ones first.
    order: Vec<String>,
}

impl Choices {
    pub fn load() -> Self {
        settings().map(|gs| Self::read(&gs)).unwrap_or_default()
    }

    pub fn read(gs: &gio::Settings) -> Self {
        let strv = |key: &str| -> Vec<String> { gs.strv(key).iter().map(|s| s.to_string()).collect() };
        Self {
            off: gs.boolean("disable-external"),
            disabled: strv("disabled"),
            enabled: strv("enabled"),
            order: strv("sort-order"),
        }
    }

    /// As in GNOME: a provider that is off by default must be in `enabled`,
    /// the others must not be in `disabled`.
    pub fn allows(&self, id: &str, default_disabled: bool) -> bool {
        let has = |l: &[String]| l.iter().any(|s| s == id);
        if default_disabled { has(&self.enabled) } else { !has(&self.disabled) }
    }

    /// Turns a provider on or off, and saves it as GNOME Settings does.
    /// It reads the keys again first: GNOME Settings may have changed them
    /// since, and we must not undo that.
    pub fn set(gs: &gio::Settings, id: &str, default_disabled: bool, on: bool) {
        let mut now = Self::read(gs);
        let (key, list) = now.turn(id, default_disabled, on);
        if let Err(e) = gs.set_strv(key, list) {
            eprintln!("cannot save search providers: {e}");
        }
    }

    /// Changes the list that holds `id`, and returns its key and new value.
    fn turn(&mut self, id: &str, default_disabled: bool, on: bool) -> (&'static str, &[String]) {
        let (key, list) =
            if default_disabled { ("enabled", &mut self.enabled) } else { ("disabled", &mut self.disabled) };
        list.retain(|s| s != id);
        if on == default_disabled {
            list.push(id.into());
        }
        (key, list.as_slice())
    }

    /// Where `id` goes: the ones in `sort-order` first, the others after.
    fn rank(&self, id: &str) -> usize {
        self.order.iter().position(|s| s == id).unwrap_or(usize::MAX)
    }

    /// Puts `list` in GNOME's order. It must be sorted by name before.
    pub fn sort(&self, list: &mut [Info]) {
        list.sort_by_key(|i| self.rank(&i.id));
    }
}

/// Saves the providers' order, all of them, as GNOME Settings does.
pub fn save_order(gs: &gio::Settings, ids: &[String]) {
    if let Err(e) = gs.set_strv("sort-order", ids) {
        eprintln!("cannot save search providers: {e}");
    }
}

/// The providers turned on, in GNOME's order, then by app name.
/// `apps` are the apps a user sees: a provider whose app is missing or hidden
/// is left out.
pub fn load(apps: &[gio::AppInfo]) -> Vec<Rc<Provider>> {
    let choices = Choices::load();
    if choices.off {
        return Vec::new();
    }
    let mut list: Vec<Info> =
        installed(apps).into_iter().filter(|i| choices.allows(&i.id, i.default_disabled)).collect();
    choices.sort(&mut list);
    list.into_iter()
        .map(|i| Rc::new(Provider { name: i.name, icon: i.icon, source: i.source, last: RefCell::default() }))
        .collect()
}

/// All the providers installed for `apps`, on or off, by app name.
pub fn installed(apps: &[gio::AppInfo]) -> Vec<Info> {
    if nirikara_core::is_fake() {
        return fake();
    }
    let mut list: Vec<Info> = Vec::new();
    for dir in glib::system_data_dirs() {
        let Ok(files) = std::fs::read_dir(dir.join("gnome-shell/search-providers")) else { continue };
        let mut files: Vec<_> =
            files.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "ini")).collect();
        files.sort();
        for file in files {
            let Some(info) = read(&file, apps) else { continue };
            // The first data dir wins, as for desktop files.
            if !list.iter().any(|i| i.id == info.id) {
                list.push(info);
            }
        }
    }
    list.sort_by_key(|i| i.name.to_lowercase());
    list
}

fn read(file: &std::path::Path, apps: &[gio::AppInfo]) -> Option<Info> {
    let kf = glib::KeyFile::new();
    kf.load_from_file(file, glib::KeyFileFlags::NONE).ok()?;
    let get = |key: &str| kf.string(GROUP, key).ok().map(String::from);
    if kf.integer(GROUP, "Version").ok()? != 2 {
        return None;
    }
    let id = get("DesktopId")?;
    let app = apps.iter().find(|a| a.id().as_deref() == Some(id.as_str()))?;
    Some(Info {
        id,
        name: app.display_name().into(),
        icon: app.icon(),
        default_disabled: kf.boolean(GROUP, "DefaultDisabled").unwrap_or(false),
        source: Source::Bus { name: get("BusName")?, path: get("ObjectPath")? },
    })
}

impl Provider {
    /// The first results for `terms`. Empty when the provider fails.
    pub async fn search(&self, terms: &[String]) -> Vec<Meta> {
        let (name, path) = match &self.source {
            Source::Fake(f) => return f(terms),
            Source::Bus { name, path } => (name, path),
        };
        match self.search_bus(name, path, terms).await {
            Ok(m) => m,
            Err(e) => {
                eprintln!("search provider {name}: {e}");
                Vec::new()
            }
        }
    }

    async fn search_bus(&self, name: &str, path: &str, terms: &[String]) -> Result<Vec<Meta>, glib::Error> {
        let conn = gio::bus_get_future(gio::BusType::Session).await?;
        let call = |method: &'static str, args: Variant, reply: &'static str| {
            let ty = glib::VariantTy::new(reply).expect("valid D-Bus type");
            conn.call_future(
                Some(name),
                path,
                IFACE,
                method,
                Some(&args),
                Some(ty),
                gio::DBusCallFlags::NONE,
                TIMEOUT_MS,
            )
        };
        // Narrow the last results when the terms only grow longer.
        let last = self.last.borrow().clone().filter(|(old, _)| is_subsearch(old, terms));
        let reply = match last {
            Some((_, ids)) => call("GetSubsearchResultSet", (ids, terms).to_variant(), "(as)").await?,
            None => call("GetInitialResultSet", (terms,).to_variant(), "(as)").await?,
        };
        let (ids,) = reply.get::<(Vec<String>,)>().unwrap_or_default();
        self.last.replace(Some((terms.to_vec(), ids.clone())));
        let first: Vec<String> = ids.into_iter().take(MAX_RESULTS).collect();
        if first.is_empty() {
            return Ok(Vec::new());
        }
        let reply = call("GetResultMetas", (first.clone(),).to_variant(), "(aa{sv})").await?;
        let (metas,) = reply.get::<(Vec<HashMap<String, Variant>>,)>().unwrap_or_default();
        // Keep the provider's order: the best result first.
        Ok(first.iter().filter_map(|id| metas.iter().find(|m| str(m, "id").as_deref() == Some(id)).map(meta)).collect())
    }

    /// Opens the result in the provider's app.
    pub fn activate(&self, id: &str, terms: &[String]) {
        let Source::Bus { name, path } = &self.source else {
            eprintln!("fake mode: {id} not opened");
            return;
        };
        let (name, path, args) = (name.clone(), path.clone(), (id, terms, 0u32).to_variant());
        nirikara_core::spawn(async move {
            let res = match gio::bus_get_future(gio::BusType::Session).await {
                Ok(c) => c
                    .call_future(
                        Some(&name),
                        &path,
                        IFACE,
                        "ActivateResult",
                        Some(&args),
                        None,
                        gio::DBusCallFlags::NONE,
                        TIMEOUT_MS,
                    )
                    .await
                    .map(|_| ()),
                Err(e) => Err(e),
            };
            if let Err(e) = res {
                eprintln!("search provider {name}: {e}");
            }
        });
    }
}

/// True when each old term is the start of the new term at its place, as in GNOME.
fn is_subsearch(old: &[String], new: &[String]) -> bool {
    old.len() <= new.len() && old.iter().zip(new).all(|(o, n)| n.starts_with(o.as_str()))
}

fn str(m: &HashMap<String, Variant>, key: &str) -> Option<String> {
    m.get(key)?.get()
}

fn meta(m: &HashMap<String, Variant>) -> Meta {
    let icon = m
        .get("icon")
        .and_then(gio::Icon::deserialize)
        .or_else(|| str(m, "gicon").and_then(|s| gio::Icon::for_string(&s).ok()))
        .or_else(|| m.get("icon-data").and_then(icon_from_data));
    Meta {
        id: str(m, "id").unwrap_or_default(),
        name: str(m, "name").unwrap_or_default(),
        description: str(m, "description").unwrap_or_default(),
        icon,
    }
}

// Gallery: a few providers on fake data.

/// (app, name, fallback icon, off by default, results). Characters is off,
/// as in GNOME, to show that state in the settings.
type Fake = (&'static str, &'static str, &'static str, bool, fn(&[String]) -> Vec<Meta>);

const FAKE: [Fake; 4] = [
    ("org.gnome.Calculator", "Calculator", "accessories-calculator", false, fake_calculator),
    ("org.gnome.Characters", "Characters", "accessories-character-map", true, fake_none),
    ("org.gnome.Nautilus", "Files", "system-file-manager", false, fake_files),
    ("org.gnome.Settings", "Settings", "preferences-system", false, fake_settings),
];

fn fake() -> Vec<Info> {
    FAKE.iter()
        .map(|&(app, name, icon, default_disabled, f)| Info {
            id: format!("{app}.desktop"),
            name: name.into(),
            icon: Some(gio::ThemedIcon::from_names(&[app, icon]).upcast()),
            default_disabled,
            source: Source::Fake(f),
        })
        .collect()
}

fn fake_none(_: &[String]) -> Vec<Meta> {
    Vec::new()
}

fn fake_meta(name: &str, description: &str, icon: Option<&str>) -> Meta {
    Meta {
        id: name.into(),
        name: name.into(),
        description: description.into(),
        icon: icon.map(|i| gio::ThemedIcon::new(i).upcast()),
    }
}

/// The items whose name or description holds every term.
fn fake_match(terms: &[String], items: &[(&str, &str, &str)]) -> Vec<Meta> {
    let hit = |text: String| terms.iter().all(|t| text.contains(&t.to_lowercase()));
    items
        .iter()
        .filter(|(n, d, _)| hit(format!("{n} {d}").to_lowercase()))
        .map(|(n, d, i)| fake_meta(n, d, Some(i)))
        .collect()
}

fn fake_files(terms: &[String]) -> Vec<Meta> {
    fake_match(
        terms,
        &[
            ("Screenshot from 2026-12-18 10-42-07.png", "~/Pictures/Screenshots", "image-x-generic"),
            ("Screen layout notes.odt", "~/Documents", "x-office-document"),
            ("Holiday photos", "~/Pictures", "folder"),
            ("Budget 2027.ods", "~/Documents", "x-office-spreadsheet"),
        ],
    )
}

fn fake_settings(terms: &[String]) -> Vec<Meta> {
    fake_match(
        terms,
        &[
            ("Displays", "Choose how to use connected monitors and screens", "video-display-symbolic"),
            ("Screen Lock", "Lock the screen when idle", "system-lock-screen-symbolic"),
            ("Sound", "Change sound levels, inputs, outputs and alert sounds", "audio-speakers-symbolic"),
        ],
    )
}

/// Sums like `12*7`: two numbers and one operator.
fn fake_calculator(terms: &[String]) -> Vec<Meta> {
    let q: String = terms.concat();
    let Some(at) = q.char_indices().skip(1).find(|(_, c)| "+-*/×÷".contains(*c)).map(|(i, _)| i) else {
        return Vec::new();
    };
    let op = q[at..].chars().next().unwrap_or('+');
    let (Ok(a), Ok(b)) = (q[..at].parse::<f64>(), q[at + op.len_utf8()..].parse::<f64>()) else { return Vec::new() };
    let r = match op {
        '+' => a + b,
        '-' => a - b,
        '*' | '×' => a * b,
        _ => a / b,
    };
    vec![fake_meta(&r.to_string(), &format!("{q} = {r}"), None)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terms(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn subsearch() {
        assert!(is_subsearch(&terms("scr"), &terms("scre")));
        assert!(is_subsearch(&terms("scr"), &terms("scr shot")));
        assert!(!is_subsearch(&terms("scre"), &terms("scr")));
        assert!(!is_subsearch(&terms("scr shot"), &terms("scr")));
        assert!(!is_subsearch(&terms("abc"), &terms("xbc")));
    }

    #[test]
    fn calculator() {
        assert_eq!(fake_calculator(&terms("12*7"))[0].name, "84");
        assert_eq!(fake_calculator(&terms("-2 + 3"))[0].name, "1");
        assert!(fake_calculator(&terms("screen")).is_empty());
    }

    #[test]
    fn choices() {
        let c = Choices {
            off: false,
            disabled: terms("a.desktop"),
            enabled: terms("b.desktop"),
            order: terms("c.desktop d.desktop"),
        };
        assert!(!c.allows("a.desktop", false));
        assert!(c.allows("b.desktop", true));
        assert!(!c.allows("c.desktop", true));
        assert!(c.allows("c.desktop", false));
        assert!(c.rank("d.desktop") > c.rank("c.desktop"));
        assert!(c.rank("a.desktop") > c.rank("d.desktop"));
    }

    #[test]
    fn turn() {
        let mut c = Choices::default();
        assert_eq!(c.turn("a.desktop", false, false), ("disabled", &terms("a.desktop")[..]));
        assert!(!c.allows("a.desktop", false));
        assert_eq!(c.turn("a.desktop", false, true), ("disabled", &[][..]));
        assert!(c.allows("a.desktop", false));
        assert_eq!(c.turn("b.desktop", true, true), ("enabled", &terms("b.desktop")[..]));
        assert!(c.allows("b.desktop", true));
        c.turn("b.desktop", true, true);
        assert_eq!(c.enabled.len(), 1);
        c.turn("b.desktop", true, false);
        assert!(!c.allows("b.desktop", true));
    }
}
