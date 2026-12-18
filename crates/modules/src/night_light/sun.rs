//! When Night Light is on: the times of the schedule, or sunset and sunrise.
//! The place for the sun is the time zone's main city, from tzdata. It needs
//! no location service, and is close enough: a few minutes off, often less.

use gtk::glib;
use nirikara_config::{NightLight, Schedule};

/// When Night Light is on, in minutes after local midnight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Window {
    /// From the first time to the second, past midnight if needed.
    Between(u32, u32),
    /// The sun never sets (polar day).
    Never,
    /// The sun never rises (polar night).
    Always,
}

impl Window {
    pub fn contains(self, now: u32) -> bool {
        match self {
            Window::Between(from, to) if from <= to => (from..to).contains(&now),
            Window::Between(from, to) => now >= from || now < to,
            Window::Never => false,
            Window::Always => true,
        }
    }

    /// Whether a start or an end falls after `from` and up to `to`. Both are
    /// local minutes since the epoch, from [`clock`].
    pub fn crossed(self, from: i64, to: i64) -> bool {
        let Window::Between(a, b) = self else { return false };
        [a, b].into_iter().any(|x| {
            let day = |t: i64| (t - x as i64).div_euclid(24 * 60);
            day(to) > day(from)
        })
    }
}

/// The window of the schedule, today. `None` with no schedule.
pub fn window(c: &NightLight) -> Option<Window> {
    match c.schedule {
        Schedule::Manual => None,
        Schedule::Times => Some(Window::Between(c.from, c.to)),
        // With no place, the times stand in for the sun.
        Schedule::Sunset => Some(place().map_or(Window::Between(c.from, c.to), |p| today(p.lat, p.lon))),
    }
}

/// Minutes after local midnight, now.
pub fn now() -> u32 {
    glib::DateTime::now_local().map_or(0, |d| (d.hour() * 60 + d.minute()) as u32)
}

/// Local minutes since the epoch, now. It goes on across days, so a check
/// can see the starts and ends it missed during a suspend.
pub fn clock() -> i64 {
    glib::DateTime::now_local().map_or(0, |d| (d.to_unix() + d.utc_offset().as_seconds()).div_euclid(60))
}

/// "07:30".
pub fn hhmm(minutes: u32) -> String {
    format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60)
}

pub struct Place {
    /// The time zone, like "Europe/Paris".
    pub zone: String,
    pub lat: f64,
    pub lon: f64,
}

/// The time zone's main city.
pub fn place() -> Option<Place> {
    let zone = glib::TimeZone::local().identifier().to_string();
    ["zone1970.tab", "zone.tab"].iter().find_map(|f| {
        let tab = std::fs::read_to_string(format!("/usr/share/zoneinfo/{f}")).ok()?;
        let (lat, lon) = find(&tab, &zone)?;
        Some(Place { zone: zone.clone(), lat, lon })
    })
}

/// The coordinates of `zone` in a tzdata table: "FR\t+4852+00220\tEurope/Paris".
fn find(tab: &str, zone: &str) -> Option<(f64, f64)> {
    let coords = tab.lines().filter(|l| !l.starts_with('#')).find_map(|l| {
        let mut cols = l.split('\t');
        let coords = cols.nth(1)?;
        (cols.next()? == zone).then_some(coords)
    })?;
    // ±DDMM±DDDMM or ±DDMMSS±DDDMMSS.
    let split = coords[1..].find(['+', '-'])? + 1;
    Some((degrees(&coords[..split], 2)?, degrees(&coords[split..], 3)?))
}

fn degrees(s: &str, digits: usize) -> Option<f64> {
    let sign = if s.starts_with('-') { -1.0 } else { 1.0 };
    let d = s.get(1..)?;
    let part = |from: usize, to: usize| d.get(from..to).filter(|p| !p.is_empty()).map_or(Some(0.0), |p| p.parse::<f64>().ok());
    let (deg, min, sec) = (part(0, digits)?, part(digits, digits + 2)?, part(digits + 2, digits + 4)?);
    Some(sign * (deg + min / 60.0 + sec / 3600.0))
}

/// Sunset to sunrise today, at this place, in local time.
fn today(lat: f64, lon: f64) -> Window {
    let Ok(now) = glib::DateTime::now_local() else { return Window::Never };
    let local = |utc_hours: f64| {
        let midnight = glib::DateTime::from_utc(now.year(), now.month(), now.day_of_month(), 0, 0, 0.0).ok()?;
        let t = midnight.add_seconds(utc_hours * 3600.0).ok()?.to_local().ok()?;
        Some((t.hour() * 60 + t.minute()) as u32)
    };
    match sun(now.day_of_year() as f64, lat, lon) {
        Sun::Up => Window::Never,
        Sun::Down => Window::Always,
        Sun::Times { rise, set } => match (local(set), local(rise)) {
            (Some(set), Some(rise)) => Window::Between(set, rise),
            _ => Window::Never,
        },
    }
}

#[derive(Debug, PartialEq)]
enum Sun {
    /// Sunrise and sunset, in hours after midnight UTC.
    Times { rise: f64, set: f64 },
    Up,
    Down,
}

/// Sunrise and sunset on a day of the year: the US Naval Observatory's short
/// method ("Almanac for Computers", 1990). Good to a minute or two.
fn sun(day: f64, lat: f64, lon: f64) -> Sun {
    let (sin, cos) = (|d: f64| d.to_radians().sin(), |d: f64| d.to_radians().cos());
    let lon_hour = lon / 15.0;
    let at = |rising: bool| {
        let t = day + ((if rising { 6.0 } else { 18.0 }) - lon_hour) / 24.0;
        let m = 0.9856 * t - 3.289;
        let l = (m + 1.916 * sin(m) + 0.020 * sin(2.0 * m) + 282.634).rem_euclid(360.0);
        let mut ra = (0.91764 * l.to_radians().tan()).atan().to_degrees().rem_euclid(360.0);
        ra += (l / 90.0).floor() * 90.0 - (ra / 90.0).floor() * 90.0;
        let sin_dec = 0.39782 * sin(l);
        let cos_dec = sin_dec.asin().cos();
        // The sun's center 50' below the horizon: refraction and its radius.
        let cos_h = (cos(90.833) - sin_dec * sin(lat)) / (cos_dec * cos(lat));
        if cos_h > 1.0 {
            return Err(Sun::Down);
        }
        if cos_h < -1.0 {
            return Err(Sun::Up);
        }
        let h = cos_h.acos().to_degrees();
        let h = if rising { 360.0 - h } else { h } / 15.0;
        Ok((h + ra / 15.0 - 0.06571 * t - 6.622 - lon_hour).rem_euclid(24.0))
    };
    match (at(true), at(false)) {
        (Ok(rise), Ok(set)) => Sun::Times { rise, set },
        (Err(e), _) | (_, Err(e)) => e,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tzdata() {
        let tab = "# comment\nFR\t+4852+00220\tEurope/Paris\nUS\t+404251-0740023\tAmerica/New_York\tEastern (most areas)\n";
        let (lat, lon) = find(tab, "Europe/Paris").unwrap();
        assert!((lat - 48.867).abs() < 0.01 && (lon - 2.333).abs() < 0.01);
        let (lat, lon) = find(tab, "America/New_York").unwrap();
        assert!((lat - 40.714).abs() < 0.01 && (lon + 74.007).abs() < 0.01);
        assert_eq!(find(tab, "Mars/Olympus"), None);
    }

    #[test]
    fn paris_in_june() {
        // 21 June: sunrise 03:47 UTC, sunset 19:58 UTC.
        let Sun::Times { rise, set } = sun(172.0, 48.867, 2.333) else { panic!() };
        assert!((rise - (3.0 + 47.0 / 60.0)).abs() < 0.05, "{rise}");
        assert!((set - (19.0 + 58.0 / 60.0)).abs() < 0.05, "{set}");
    }

    #[test]
    fn polar() {
        assert_eq!(sun(172.0, 78.0, 15.0), Sun::Up);
        assert_eq!(sun(355.0, 78.0, 15.0), Sun::Down);
    }

    #[test]
    fn windows() {
        let night = Window::Between(20 * 60, 6 * 60);
        assert!(night.contains(23 * 60) && night.contains(60) && !night.contains(12 * 60));
        let day = Window::Between(9 * 60, 17 * 60);
        assert!(day.contains(12 * 60) && !day.contains(18 * 60));
        assert!(!Window::Between(60, 60).contains(60));
    }

    #[test]
    fn crossings() {
        let night = Window::Between(20 * 60, 6 * 60);
        let day = 24 * 60 * 1000;
        // 17:00 to 09:00 the next day: both ends passed, the inside did not change.
        assert!(night.crossed(day + 17 * 60, day + 24 * 60 + 9 * 60));
        assert!(!night.crossed(day + 7 * 60, day + 19 * 60));
        assert!(night.crossed(day + 19 * 60 + 59, day + 20 * 60));
        assert!(!night.crossed(day + 20 * 60, day + 20 * 60));
        assert!(!Window::Always.crossed(0, 10 * day));
    }
}
