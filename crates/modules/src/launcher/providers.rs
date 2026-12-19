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

pub struct Provider {
    /// The provider's app: its name and icon head its group.
    pub name: String,
    pub icon: Option<gio::Icon>,
    source: Source,
    /// The last terms and their result ids, for a sub-search.
    last: RefCell<Option<(Vec<String>, Vec<String>)>>,
}

/// GNOME's choices for search providers, made in GNOME Settings > Search.
#[derive(Default)]
struct Choices {
    /// No provider at all.
    off: bool,
    disabled: Vec<String>,
    /// Providers that are off by default, turned on.
    enabled: Vec<String>,
    /// Desktop ids, first ones first.
    order: Vec<String>,
}

impl Choices {
    fn load() -> Self {
        const SCHEMA: &str = "org.gnome.desktop.search-providers";
        if gio::SettingsSchemaSource::default().and_then(|s| s.lookup(SCHEMA, true)).is_none() {
            return Self::default();
        }
        let gs = gio::Settings::new(SCHEMA);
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
    fn allows(&self, id: &str, default_disabled: bool) -> bool {
        let has = |l: &[String]| l.iter().any(|s| s == id);
        if default_disabled { has(&self.enabled) } else { !has(&self.disabled) }
    }

    /// Where `id` goes: the ones in `sort-order` first, the others after.
    fn rank(&self, id: &str) -> usize {
        self.order.iter().position(|s| s == id).unwrap_or(usize::MAX)
    }
}

/// The providers installed and turned on, in GNOME's order, then by app name.
/// `apps` are the apps a user sees: a provider whose app is missing or hidden
/// is left out.
pub fn load(apps: &[gio::AppInfo]) -> Vec<Rc<Provider>> {
    if nirikara_core::is_fake() {
        return fake();
    }
    let choices = Choices::load();
    if choices.off {
        return Vec::new();
    }
    let mut seen = Vec::new();
    let mut list = Vec::new();
    for dir in glib::system_data_dirs() {
        let Ok(files) = std::fs::read_dir(dir.join("gnome-shell/search-providers")) else { continue };
        let mut files: Vec<_> =
            files.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "ini")).collect();
        files.sort();
        for file in files {
            let Some((id, p)) = read(&file, apps, &choices) else { continue };
            // The first data dir wins, as for desktop files.
            if !seen.contains(&id) {
                list.push((choices.rank(&id), Rc::new(p)));
                seen.push(id);
            }
        }
    }
    list.sort_by_key(|(rank, p)| (*rank, p.name.to_lowercase()));
    list.into_iter().map(|(_, p)| p).collect()
}

fn read(file: &std::path::Path, apps: &[gio::AppInfo], choices: &Choices) -> Option<(String, Provider)> {
    let kf = glib::KeyFile::new();
    kf.load_from_file(file, glib::KeyFileFlags::NONE).ok()?;
    let get = |key: &str| kf.string(GROUP, key).ok().map(String::from);
    if kf.integer(GROUP, "Version").ok()? != 2 {
        return None;
    }
    let id = get("DesktopId")?;
    if !choices.allows(&id, kf.boolean(GROUP, "DefaultDisabled").unwrap_or(false)) {
        return None;
    }
    let app = apps.iter().find(|a| a.id().as_deref() == Some(id.as_str()))?;
    let source = Source::Bus { name: get("BusName")?, path: get("ObjectPath")? };
    Some((id, Provider { name: app.display_name().into(), icon: app.icon(), source, last: RefCell::default() }))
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

fn fake() -> Vec<Rc<Provider>> {
    let provider = |name: &str, icons: &[&str], f| {
        let icon = gio::ThemedIcon::from_names(icons).upcast();
        Rc::new(Provider { name: name.into(), icon: Some(icon), source: Source::Fake(f), last: RefCell::default() })
    };
    vec![
        provider("Calculator", &["org.gnome.Calculator", "accessories-calculator"], fake_calculator),
        provider("Files", &["org.gnome.Nautilus", "system-file-manager"], fake_files),
        provider("Settings", &["org.gnome.Settings", "preferences-system"], fake_settings),
    ]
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
}
