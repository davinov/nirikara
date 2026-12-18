//! A nirikara plugin: the weather under the calendar, like GNOME Shell. It shows
//! the weather now and in the next hours, for the city in the plugin's options.
//! Data from Open-Meteo (free, no key), fetched with curl every 30 minutes.
//! Built as `libweather.so`; install it next to `weather.plugin` (see the plugin docs in website/).
//! In the gallery it fetches nothing: a knob sets a fake state.

use adw::prelude::*;
use gtk::glib::{self, subclass::prelude::*};
use gtk::gio;
use nirikara_plugin::{Extension, Point, implement, is_gallery, launch, options};
use std::ffi::c_void;

/// The plugin's module name, for its options.
const MODULE: &str = "weather";
/// How often to fetch, in seconds.
const EVERY: u32 = 30 * 60;
/// Columns: now, then the next hours.
const COLUMNS: usize = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct Hour {
    /// "Now", or the hour ("14:00").
    pub label: String,
    pub icon: &'static str,
    /// The sky in words, for the tooltip.
    pub sky: &'static str,
    pub temp: f64,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum State {
    #[default]
    Loading,
    /// No city in the options.
    NoCity,
    Failed(String),
    Ready { place: String, hours: Vec<Hour> },
}

/// The icon and words for a WMO weather code, as Open-Meteo gives it.
fn sky(code: i64, day: bool) -> (&'static str, &'static str) {
    match code {
        0 if day => ("weather-clear-symbolic", "Clear"),
        0 => ("weather-clear-night-symbolic", "Clear"),
        1 | 2 if day => ("weather-few-clouds-symbolic", "Partly cloudy"),
        1 | 2 => ("weather-few-clouds-night-symbolic", "Partly cloudy"),
        3 => ("weather-overcast-symbolic", "Overcast"),
        45 | 48 => ("weather-fog-symbolic", "Fog"),
        51..=57 => ("weather-showers-scattered-symbolic", "Drizzle"),
        61..=67 | 80..=82 => ("weather-showers-symbolic", "Rain"),
        71..=77 | 85 | 86 => ("weather-snow-symbolic", "Snow"),
        95..=99 => ("weather-storm-symbolic", "Thunderstorm"),
        _ => ("weather-severe-alert-symbolic", "Unknown"),
    }
}

/// Fahrenheit where people use it, from the locale, like GNOME.
fn fahrenheit() -> bool {
    let locale = ["LC_ALL", "LC_MEASUREMENT", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()));
    let country = locale.as_deref().and_then(|l| l.split(['.', '@']).next()).and_then(|l| l.split('_').nth(1));
    matches!(country, Some("US" | "LR" | "MM"))
}

/// Open-Meteo's forecast: the current weather, then the next hours.
fn parse(json: &str) -> Option<Vec<Hour>> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let hour = |label: String, code: &serde_json::Value, day: &serde_json::Value, temp: &serde_json::Value| {
        let (icon, sky) = sky(code.as_i64()?, day.as_i64() != Some(0));
        Some(Hour { label, icon, sky, temp: temp.as_f64()? })
    };
    let now = &v["current"];
    let mut hours = vec![hour("Now".into(), &now["weather_code"], &now["is_day"], &now["temperature_2m"])?];
    // Times are local to the city, "2026-12-17T14:15": they sort as text.
    let now_time = now["time"].as_str()?;
    let h = &v["hourly"];
    for (i, time) in h["time"].as_array()?.iter().enumerate() {
        let Some(time) = time.as_str().filter(|t| *t > now_time) else { continue };
        if hours.len() == COLUMNS {
            break;
        }
        let label = time.get(11..16)?.to_string();
        hours.push(hour(label, &h["weather_code"][i], &h["is_day"][i], &h["temperature_2m"][i])?);
    }
    Some(hours)
}

/// The body of a URL, with curl (pacman needs it, so it is always there).
async fn get(url: &str) -> Result<String, String> {
    let flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE;
    let args = ["curl", "-sfL", "--max-time", "20", url].map(std::ffi::OsStr::new);
    let proc = gio::Subprocess::newv(&args, flags).map_err(|e| e.to_string())?;
    let (out, _) = proc.communicate_utf8_future(None).await.map_err(|e| e.to_string())?;
    match proc.exit_status() {
        0 => Ok(out.map(|o| o.to_string()).unwrap_or_default()),
        _ => Err("Cannot reach Open-Meteo".into()),
    }
}

/// The city's name and forecast.
async fn fetch(city: &str) -> Result<(String, Vec<Hour>), String> {
    let name = glib::Uri::escape_string(city, None, false);
    let found = get(&format!("https://geocoding-api.open-meteo.com/v1/search?count=1&name={name}")).await?;
    let found: serde_json::Value = serde_json::from_str(&found).map_err(|e| e.to_string())?;
    let place = &found["results"][0];
    let (Some(lat), Some(lon)) = (place["latitude"].as_f64(), place["longitude"].as_f64()) else {
        return Err(format!("No city named “{city}”"));
    };
    let unit = if fahrenheit() { "&temperature_unit=fahrenheit" } else { "" };
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&timezone=auto&forecast_hours=8{unit}\
         &current=temperature_2m,weather_code,is_day&hourly=temperature_2m,weather_code,is_day"
    );
    let hours = parse(&get(&url).await?).ok_or("Open-Meteo sent an answer we cannot read")?;
    Ok((place["name"].as_str().unwrap_or(city).to_string(), hours))
}

/// Fake data, for the gallery.
fn fake(id: &str) -> State {
    let hour = |label: &str, code, day, temp| {
        let (icon, sky) = sky(code, day);
        Hour { label: label.into(), icon, sky, temp }
    };
    match id {
        "loading" => State::Loading,
        "nocity" => State::NoCity,
        "failed" => State::Failed("Cannot reach Open-Meteo".into()),
        _ => State::Ready {
            place: "Paris".into(),
            hours: vec![
                hour("Now", 2, true, 8.0),
                hour("15:00", 3, true, 9.0),
                hour("16:00", 61, true, 8.0),
                hour("17:00", 61, false, 7.0),
                hour("18:00", 0, false, 5.0),
            ],
        },
    }
}

/// The gallery's states: (id, label).
const FAKE: [(&str, &str); 4] = [("ready", "Forecast"), ("loading", "Loading"), ("nocity", "No City"), ("failed", "Offline")];

thread_local! {
    /// The live object, for the gallery's knob.
    static ITEM: glib::WeakRef<WeatherItem> = glib::WeakRef::new();
}

mod imp {
    use super::*;
    use std::cell::RefCell;

    /// Updates one widget. Returns false once the widget is gone.
    pub type Watcher = Box<dyn Fn(&State) -> bool>;

    #[derive(Default)]
    pub struct WeatherItem {
        pub state: RefCell<State>,
        pub watchers: RefCell<Vec<Watcher>>,
        /// The city of the last fetch.
        pub city: RefCell<String>,
        pub timer: RefCell<Option<glib::SourceId>>,
        pub monitor: RefCell<Option<gio::FileMonitor>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for WeatherItem {
        const NAME: &'static str = "NirikaraWeatherItem";
        type Type = super::WeatherItem;
    }

    impl ObjectImpl for WeatherItem {
        /// The plugin turned on: fetch now, every 30 minutes, and when the city changes.
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            ITEM.with(|i| i.set(Some(&*obj)));
            if is_gallery() {
                obj.set_state(fake(FAKE[0].0));
                return;
            }
            obj.fetch();
            let weak = obj.downgrade();
            let id = glib::timeout_add_seconds_local(EVERY, move || {
                if let Some(o) = weak.upgrade() {
                    o.fetch();
                }
                glib::ControlFlow::Continue
            });
            self.timer.replace(Some(id));
            // The whole config file: fetch only when the city changed.
            let weak = obj.downgrade();
            self.monitor.replace(options::watch(move || {
                if let Some(o) = weak.upgrade().filter(|o| *o.imp().city.borrow() != city()) {
                    o.fetch();
                }
            }));
        }

        /// The plugin turned off.
        fn dispose(&self) {
            if let Some(id) = self.timer.take() {
                id.remove();
            }
            self.monitor.take();
        }
    }
}

glib::wrapper! {
    pub struct WeatherItem(ObjectSubclass<imp::WeatherItem>);
}

/// The "City" option.
fn city() -> String {
    options::get(MODULE, "city").map(|c| c.trim().to_string()).unwrap_or_default()
}

impl WeatherItem {
    fn set_state(&self, state: State) {
        if *self.imp().state.borrow() != state {
            self.imp().state.replace(state);
            let s = self.imp().state.borrow();
            self.imp().watchers.borrow_mut().retain(|f| f(&s));
        }
    }

    fn fetch(&self) {
        let city = city();
        let old = self.imp().city.replace(city.clone());
        if city.is_empty() {
            self.set_state(State::NoCity);
            return;
        }
        // A new city: drop the old city's forecast, so an error shows.
        if old != city {
            self.set_state(State::Loading);
        }
        let weak = self.downgrade();
        glib::spawn_future_local(async move {
            let result = fetch(&city).await;
            // Drop the answer when the city changed since.
            let Some(o) = weak.upgrade().filter(|o| *o.imp().city.borrow() == city) else { return };
            match result {
                Ok((place, hours)) => o.set_state(State::Ready { place, hours }),
                // Offline for a while: keep the last forecast. It is for this
                // city, since a new city resets the state.
                Err(_) if matches!(*o.imp().state.borrow(), State::Ready { .. }) => {}
                Err(e) => o.set_state(State::Failed(e)),
            }
        });
    }
}

/// Fills `body` for a state.
fn fill(body: &gtk::Box, place: &gtk::Label, state: &State) {
    while let Some(c) = body.first_child() {
        body.remove(&c);
    }
    let message = |text: &str| {
        let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).css_classes(["dim-label"]).build();
        body.append(&l);
    };
    place.set_label("");
    match state {
        State::Loading => message("Loading…"),
        State::NoCity => message("Choose a city"),
        State::Failed(e) => message(e),
        State::Ready { place: name, hours } => {
            place.set_label(name);
            for h in hours {
                let column = gtk::Box::builder()
                    .orientation(gtk::Orientation::Vertical)
                    .spacing(4)
                    .hexpand(true)
                    .tooltip_text(h.sky)
                    .build();
                column.append(&gtk::Label::builder().label(&h.label).css_classes(["caption", "dim-label", "numeric"]).build());
                column.append(&gtk::Image::builder().icon_name(h.icon).pixel_size(24).build());
                column.append(&gtk::Label::builder().label(format!("{:.0}°", h.temp)).css_classes(["numeric"]).build());
                body.append(&column);
            }
        }
    }
}

impl Extension for WeatherItem {
    fn create(&self) -> gtk::Widget {
        let title = gtk::Label::builder().label("Weather").css_classes(["heading"]).hexpand(true).xalign(0.0).build();
        let place = gtk::Label::builder()
            .css_classes(["dim-label"])
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        let top = gtk::Box::builder().spacing(8).build();
        top.append(&title);
        top.append(&place);
        let body = gtk::Box::builder().homogeneous(true).build();
        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).margin_top(10).margin_bottom(10).margin_start(10).margin_end(10).build();
        content.append(&top);
        content.append(&body);
        // A click opens the plugin's settings, to change the city.
        let button = gtk::Button::builder().child(&content).css_classes(["card", "weather"]).build();
        button.connect_clicked(|_| {
            if !is_gallery() {
                launch::settings(Some("plugin.weather"));
            }
        });
        fill(&body, &place, &self.imp().state.borrow());
        let (body, place) = (body.downgrade(), place.downgrade());
        self.imp().watchers.borrow_mut().push(Box::new(move |s| match (body.upgrade(), place.upgrade()) {
            (Some(b), Some(p)) => {
                fill(&b, &p, s);
                true
            }
            _ => false,
        }));
        button.upcast()
    }
}

mod knobs_imp {
    use super::*;

    #[derive(Default)]
    pub struct WeatherKnobs;

    #[glib::object_subclass]
    impl ObjectSubclass for WeatherKnobs {
        const NAME: &'static str = "NirikaraWeatherKnobs";
        type Type = super::WeatherKnobs;
    }

    impl ObjectImpl for WeatherKnobs {}
}

glib::wrapper! {
    /// Gallery only: sets the fake state.
    pub struct WeatherKnobs(ObjectSubclass<knobs_imp::WeatherKnobs>);
}

impl Extension for WeatherKnobs {
    fn create(&self) -> gtk::Widget {
        let section = adw::ExpanderRow::builder().title("Weather").subtitle("Plugin").build();
        let row = adw::ComboRow::builder()
            .title("State")
            .model(&gtk::StringList::new(&FAKE.map(|f| f.1)))
            .build();
        row.connect_selected_notify(|r| {
            if let Some(item) = ITEM.with(|i| i.upgrade()) {
                item.set_state(fake(FAKE[r.selected() as usize].0));
            }
        });
        section.add_row(&row);
        section.upcast()
    }
}

mod prefs_imp {
    use super::*;

    #[derive(Default)]
    pub struct WeatherPrefs;

    #[glib::object_subclass]
    impl ObjectSubclass for WeatherPrefs {
        const NAME: &'static str = "NirikaraWeatherPrefs";
        type Type = super::WeatherPrefs;
    }

    impl ObjectImpl for WeatherPrefs {}
}

glib::wrapper! {
    /// The plugin's settings: the city.
    pub struct WeatherPrefs(ObjectSubclass<prefs_imp::WeatherPrefs>);
}

impl Extension for WeatherPrefs {
    fn create(&self) -> gtk::Widget {
        let row = adw::EntryRow::builder().title("City").show_apply_button(true).text(city()).build();
        // Saved on Enter or the apply button, not on each key.
        row.connect_apply(|r| options::set(MODULE, "city", r.text().trim()));
        let group = adw::PreferencesGroup::builder().title("Location").build();
        group.add(&row);
        let page = adw::PreferencesPage::new();
        page.add(&group);
        page.upcast()
    }
}

/// libpeas calls it when it loads the plugin.
///
/// # Safety
/// Called by libpeas only, with its PeasObjectModule.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn peas_register_types(module: *mut c_void) {
    unsafe {
        implement::<WeatherItem>(module, Point::CalendarItem);
        implement::<WeatherPrefs>(module, Point::Prefs);
        implement::<WeatherKnobs>(module, Point::GalleryKnobs);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_now_and_the_next_hours() {
        let json = r#"{
            "current": {"time": "2026-12-17T14:15", "temperature_2m": 8.4, "weather_code": 2, "is_day": 1},
            "hourly": {
                "time": ["2026-12-17T14:00", "2026-12-17T15:00", "2026-12-17T16:00", "2026-12-17T17:00",
                         "2026-12-17T18:00", "2026-12-17T19:00"],
                "temperature_2m": [8.0, 9.1, 8.0, 7.0, 5.2, 4.0],
                "weather_code": [2, 3, 61, 61, 0, 0],
                "is_day": [1, 1, 1, 0, 0, 0]
            }
        }"#;
        let hours = super::parse(json).unwrap();
        let labels: Vec<_> = hours.iter().map(|h| h.label.as_str()).collect();
        assert_eq!(labels, ["Now", "15:00", "16:00", "17:00", "18:00"]);
        assert_eq!(hours[0].icon, "weather-few-clouds-symbolic");
        assert_eq!(hours[4].icon, "weather-clear-night-symbolic");
        assert_eq!(hours[1].temp, 9.1);
        assert!(super::parse("{}").is_none());
    }
}
