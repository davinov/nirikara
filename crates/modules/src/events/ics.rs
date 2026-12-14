//! Just enough iCalendar to list events: start, end, title, and simple repeats.

use gtk::glib::{DateTime, TimeZone};

#[derive(Clone, Debug)]
pub struct Event {
    pub title: String,
    /// Local time.
    pub start: DateTime,
    /// Local time, after the event (exclusive).
    pub end: DateTime,
    pub all_day: bool,
}

#[derive(Default)]
struct VEvent {
    uid: String,
    summary: String,
    start: Option<(DateTime, bool)>,
    end: Option<DateTime>,
    rrule: Option<String>,
    exdates: Vec<DateTime>,
    recurrence_id: Option<DateTime>,
    cancelled: bool,
}

/// The events of these iCalendar objects (one calendar) that overlap `[from, to)`.
pub fn events(objects: &[String], from: &DateTime, to: &DateTime) -> Vec<Event> {
    let all: Vec<VEvent> = objects.iter().flat_map(|o| parse(o)).collect();
    let mut out = Vec::new();
    for ev in &all {
        let Some((start, all_day)) = ev.start.clone() else { continue };
        if ev.cancelled {
            continue;
        }
        let end = ev.end.clone().unwrap_or_else(|| if all_day { start.add_days(1).unwrap() } else { start.clone() });
        let len = end.difference(&start);
        // Moved or removed repeats come as their own object, with a RECURRENCE-ID.
        let skip: Vec<i64> = ev
            .exdates
            .iter()
            .chain(
                all.iter()
                    .filter(|o| ev.recurrence_id.is_none() && o.uid == ev.uid)
                    .filter_map(|o| o.recurrence_id.as_ref()),
            )
            .map(DateTime::to_unix)
            .collect();
        let starts = match (&ev.rrule, &ev.recurrence_id) {
            (Some(rule), None) => repeats(&start, rule, to),
            _ => vec![start],
        };
        for s in starts.into_iter().filter(|s| !skip.contains(&s.to_unix())) {
            let e = s.add(len).unwrap();
            if s < *to && (e > *from || s >= *from) {
                let local = |d: &DateTime| d.to_local().unwrap();
                out.push(Event { title: ev.summary.clone(), start: local(&s), end: local(&e), all_day });
            }
        }
    }
    out
}

fn parse(text: &str) -> Vec<VEvent> {
    let text = text.replace("\r\n", "\n").replace("\n ", "").replace("\n\t", "");
    let (mut out, mut ev, mut depth) = (Vec::new(), None::<VEvent>, 0);
    for line in text.lines() {
        match line {
            "BEGIN:VEVENT" => ev = Some(VEvent::default()),
            "END:VEVENT" => out.extend(ev.take()),
            // A VALARM inside the event has its own SUMMARY: skip it.
            l if ev.is_some() && l.starts_with("BEGIN:") => depth += 1,
            l if ev.is_some() && l.starts_with("END:") => depth -= 1,
            _ => {}
        }
        let (Some(ev), 0) = (ev.as_mut(), depth) else { continue };
        let Some((head, value)) = line.split_once(':') else { continue };
        let (name, params) = head.split_once(';').unwrap_or((head, ""));
        match name {
            "UID" => ev.uid = value.into(),
            "SUMMARY" => ev.summary = unescape(value),
            "STATUS" => ev.cancelled = value == "CANCELLED",
            "RRULE" => ev.rrule = Some(value.into()),
            "DTSTART" => ev.start = date(params, value),
            "DTEND" => ev.end = date(params, value).map(|d| d.0),
            "RECURRENCE-ID" => ev.recurrence_id = date(params, value).map(|d| d.0),
            "EXDATE" => ev.exdates.extend(value.split(',').filter_map(|v| date(params, v)).map(|d| d.0)),
            _ => {}
        }
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("\\n", " ").replace("\\N", " ").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\")
}

/// A DATE or DATE-TIME value, in its own time zone. `true` for a whole day.
fn date(params: &str, value: &str) -> Option<(DateTime, bool)> {
    let num = |r: std::ops::Range<usize>| value.get(r)?.parse::<i32>().ok();
    let (y, m, d) = (num(0..4)?, num(4..6)?, num(6..8)?);
    if value.len() == 8 {
        return Some((DateTime::from_local(y, m, d, 0, 0, 0.0).ok()?, true));
    }
    let (h, min, s) = (num(9..11)?, num(11..13)?, num(13..15)?);
    let tz = if value.ends_with('Z') {
        TimeZone::utc()
    } else {
        params.split(';').find_map(|p| p.strip_prefix("TZID=")).and_then(zone).unwrap_or_else(TimeZone::local)
    };
    Some((DateTime::new(&tz, y, m, d, h, min, s.into()).ok()?, false))
}

/// "Europe/Paris", also behind a prefix like "/freeassociation.sourceforge.net/".
/// shortcut: Windows zone names ("W. Europe Standard Time") fall back to local time; map them if users ask.
fn zone(id: &str) -> Option<TimeZone> {
    let id = id.trim_matches('"');
    let parts: Vec<&str> = id.split('/').collect();
    (0..parts.len()).map(|i| parts[i..].join("/")).find_map(|id| {
        // glib gives UTC for a name it does not know.
        let tz = TimeZone::new(Some(&id));
        (tz.identifier() == id).then_some(tz)
    })
}

/// The starts of a repeating event, until `to`.
/// shortcut: only FREQ, INTERVAL, COUNT, UNTIL and plain weekly BYDAY. Other rules show the
/// first time only; add them if real calendars need them.
fn repeats(start: &DateTime, rule: &str, to: &DateTime) -> Vec<DateTime> {
    let (mut freq, mut interval, mut count, mut until, mut days) = ("", 1, None, None, Vec::new());
    for part in rule.split(';') {
        let (k, v) = part.split_once('=').unwrap_or((part, ""));
        match k {
            "FREQ" => freq = v,
            "INTERVAL" => interval = v.parse().unwrap_or(1),
            "COUNT" => count = v.parse::<usize>().ok(),
            "UNTIL" => until = date("", v).map(|d| d.0),
            "BYDAY" if freq == "WEEKLY" => {
                const DAYS: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
                days = v.split(',').filter_map(|d| DAYS.iter().position(|x| *x == d)).map(|i| i as i32).collect();
                if days.len() != v.split(',').count() {
                    return vec![start.clone()];
                }
                days.sort();
            }
            "WKST" => {}
            _ => return vec![start.clone()],
        }
    }
    let monday = start.add_days(1 - start.day_of_week()).unwrap();
    let step = |k: i32| -> Vec<DateTime> {
        let n = k * interval;
        match freq {
            "DAILY" => start.add_days(n).into_iter().collect(),
            "WEEKLY" if !days.is_empty() => {
                let week = monday.add_weeks(n).unwrap();
                days.iter().filter_map(|d| week.add_days(*d).ok()).filter(|d| d >= start).collect()
            }
            "WEEKLY" => start.add_weeks(n).into_iter().collect(),
            // Skip months without this day, as the RFC says (glib clamps it).
            "MONTHLY" => start.add_months(n).into_iter().filter(|d| d.day_of_month() == start.day_of_month()).collect(),
            "YEARLY" => start.add_years(n).into_iter().filter(|d| d.day_of_month() == start.day_of_month()).collect(),
            _ => Vec::new(),
        }
    };
    if !["DAILY", "WEEKLY", "MONTHLY", "YEARLY"].contains(&freq) {
        return vec![start.clone()];
    }
    let mut out = Vec::new();
    // The cap stops a bad rule; it covers a daily event for about 50 years.
    for k in 0..20_000 {
        for d in step(k) {
            if out.len() >= count.unwrap_or(usize::MAX) || until.as_ref().is_some_and(|u| d > *u) || d >= *to {
                return out;
            }
            out.push(d);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(y: i32, m: i32, d: i32) -> DateTime {
        DateTime::new(&TimeZone::utc(), y, m, d, 0, 0, 0.0).unwrap()
    }

    fn days(objects: &[&str]) -> Vec<String> {
        let objects: Vec<String> = objects.iter().map(|s| s.to_string()).collect();
        let mut out: Vec<String> = events(&objects, &utc(2026, 12, 1), &utc(2027, 1, 1))
            .iter()
            .map(|e| format!("{} {}", e.start.to_utc().unwrap().format("%d %H:%M").unwrap(), e.title))
            .collect();
        out.sort();
        out
    }

    #[test]
    fn weekly_with_exception() {
        let master = "BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Stand\r\n -up\r\nDTSTART;TZID=/freeassociation.sourceforge.net/Europe/Paris:20261130T100000\r\n\
            DTEND;TZID=Europe/Paris:20261130T103000\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,TH;COUNT=6\r\n\
            EXDATE;TZID=Europe/Paris:20261203T100000\r\nBEGIN:VALARM\r\nSUMMARY:alarm\r\nEND:VALARM\r\nEND:VEVENT\r\n";
        let moved = "BEGIN:VEVENT\nUID:a\nSUMMARY:Stand-up moved\nRECURRENCE-ID;TZID=Europe/Paris:20261207T100000\n\
            DTSTART:20261207T150000Z\nEND:VEVENT";
        // Six times from Mon 30 Nov: 30 Nov is before the range, 3 Dec is removed, 7 Dec moved.
        assert_eq!(
            days(&[master, moved]),
            ["07 15:00 Stand-up moved", "10 09:00 Stand-up", "14 09:00 Stand-up", "17 09:00 Stand-up",]
        );
    }

    #[test]
    fn all_day_monthly_and_cancelled() {
        let monthly =
            "BEGIN:VEVENT\nUID:b\nSUMMARY:Rent\\, flat\nDTSTART;VALUE=DATE:20260131\nRRULE:FREQ=MONTHLY\nEND:VEVENT";
        let cancelled = "BEGIN:VEVENT\nUID:c\nSUMMARY:Gone\nSTATUS:CANCELLED\nDTSTART:20261205T100000Z\nEND:VEVENT";
        let ev = events(&[monthly.into(), cancelled.into()], &utc(2026, 12, 1), &utc(2027, 1, 1));
        assert_eq!(ev.len(), 1);
        assert_eq!((ev[0].title.as_str(), ev[0].all_day, ev[0].start.day_of_month()), ("Rent, flat", true, 31));
    }
}
