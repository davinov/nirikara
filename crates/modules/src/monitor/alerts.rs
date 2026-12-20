//! When to warn: each rule must hold for its time before its alert shows, and
//! an alert shows once, until its cause goes away.

use super::sample::Reading;
use nirikara_config::Monitor;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub struct Alert {
    /// "app:<name>", "memory", "temperature", "disk:home" or "disk:/".
    pub key: String,
    pub title: String,
    pub body: String,
    pub icon: Option<String>,
    /// The app's processes, for "End App".
    pub pids: Vec<i32>,
}

#[derive(Default)]
pub struct Watch {
    /// Seconds each rule has held.
    over: HashMap<String, f64>,
    /// Shown or dismissed: quiet until the cause goes away.
    done: HashSet<String>,
}

impl Watch {
    /// After a reading `secs` after the last one: the new alerts, and all the
    /// alerts that hold (past their time), shown or not.
    pub fn check(&mut self, r: &Reading, c: &Monitor, secs: f64) -> (Vec<Alert>, Vec<Alert>) {
        let mut holding = Vec::new();
        let gb = |b: u64| b as f64 / 1e9;
        if c.app_cpu.on {
            for app in &r.apps {
                // In cores: 100 is one full core, like `top`.
                let core = app.cpu * r.cores as f64;
                if core >= c.app_cpu.limit && !c.ignored_apps.contains(&app.name) {
                    let body = format!("{:.0}% of a core for {}", core, minutes(c.app_cpu.minutes));
                    let a = Alert { key: format!("app:{}", app.name), title: format!("{} is very busy", app.name), body, icon: app.icon.clone(), pids: app.pids.clone() };
                    holding.push((a, &c.app_cpu));
                }
            }
        }
        if c.memory.on && r.mem_total > 0 && 100.0 * r.mem_used as f64 / r.mem_total as f64 >= c.memory.limit {
            let body = format!("{:.1} of {:.0} GB used", gb(r.mem_used), gb(r.mem_total));
            holding.push((plain("memory", "Memory almost full", body), &c.memory));
        }
        // The CPU says when it slows down to cool off. When it does not, its
        // temperature above the limit is the best guess.
        if c.temperature.on {
            let a = match (r.throttled, r.temp) {
                (Some(true), Some(t)) => Some(plain("temperature", "The processor is too hot", format!("{t:.0} °C: it slows down to cool off"))),
                (Some(true), None) => Some(plain("temperature", "The processor is too hot", "It slows down to cool off".into())),
                (None, Some(t)) if t >= c.temperature.limit => Some(plain("temperature", "The processor is very hot", format!("{t:.0} °C: it may slow down"))),
                _ => None,
            };
            holding.extend(a.map(|a| (a, &c.temperature)));
        }
        // Each disk has its own key, so each is sent once and comes back on its own.
        for (key, place, free, total) in [("disk:home", "in the home folder", r.disk_free, r.disk_total), ("disk:/", "on /", r.root_free, r.root_total)] {
            if c.disk.on && total > 0 && gb(free) < c.disk.limit {
                holding.push((plain(key, "Disk almost full", format!("{:.1} GB left {place}", gb(free))), &c.disk));
            }
        }

        let keys: HashSet<String> = holding.iter().map(|(a, _)| a.key.clone()).collect();
        self.over.retain(|k, _| keys.contains(k));
        self.done.retain(|k| keys.contains(k));
        let (mut new, mut held) = (Vec::new(), Vec::new());
        for (a, rule) in holding {
            let secs_held = self.over.entry(a.key.clone()).or_insert(0.0);
            *secs_held += secs;
            if *secs_held >= f64::from(rule.minutes) * 60.0 {
                if self.done.insert(a.key.clone()) {
                    new.push(a.clone());
                }
                held.push(a);
            }
        }
        (new, held)
    }
}

fn plain(key: &str, title: &str, body: String) -> Alert {
    Alert { key: key.into(), title: title.into(), body, icon: None, pids: Vec::new() }
}

fn minutes(m: u32) -> String {
    match m {
        0 => "a moment".into(),
        1 => "1 minute".into(),
        m => format!("{m} minutes"),
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::sample::App;

    fn busy(cpu: f64) -> Reading {
        let app = App { name: "Firefox".into(), cpu, ..App::default() };
        Reading { cores: 4, apps: vec![app], ..Reading::default() }
    }

    #[test]
    fn an_app_alert_waits_its_minutes_then_shows_once() {
        let c = Monitor::default(); // 90 % of a core for 2 minutes
        let mut w = Watch::default();
        let r = busy(25.0); // 100 % of one core out of 4
        assert_eq!(w.check(&r, &c, 60.0), (vec![], vec![]));
        let (new, held) = w.check(&r, &c, 60.0);
        assert_eq!((new.len(), held.len()), (1, 1));
        let (new, held) = w.check(&r, &c, 60.0);
        assert!(new.is_empty(), "shown once");
        assert_eq!(held[0].key, "app:Firefox", "but it still holds");
        // Calm again, then busy again: it starts over.
        assert_eq!(w.check(&busy(1.0), &c, 5.0), (vec![], vec![]));
        assert_eq!(w.check(&r, &c, 60.0), (vec![], vec![]));
    }

    #[test]
    fn ignored_apps_and_rules_that_are_off_stay_quiet() {
        let mut c = Monitor::default();
        c.ignored_apps.push("Firefox".into());
        assert_eq!(Watch::default().check(&busy(25.0), &c, 600.0), (vec![], vec![]));
        let mut c = Monitor::default();
        c.disk.on = false;
        let r = Reading { disk_total: 100_000_000_000, disk_free: 1_000_000_000, ..Reading::default() };
        assert_eq!(Watch::default().check(&r, &c, 1.0), (vec![], vec![]));
        c.disk.on = true;
        let (new, held) = Watch::default().check(&r, &c, 1.0);
        assert_eq!((new[0].key.as_str(), held[0].key.as_str()), ("disk:home", "disk:home"));
    }

    #[test]
    fn throttling_replaces_the_temperature_limit() {
        let c = Monitor::default(); // 95 °C for 1 minute
        let hot = |throttled, temp| Reading { throttled, temp: Some(temp), ..Reading::default() };
        // The CPU tells: it throttles at 80 °C, and not at 99 °C.
        let mut w = Watch::default();
        assert!(w.check(&hot(Some(true), 80.0), &c, 30.0).0.is_empty(), "not yet a minute");
        let (new, _) = w.check(&hot(Some(true), 80.0), &c, 30.0);
        assert_eq!((new[0].title.as_str(), new[0].body.as_str()), ("The processor is too hot", "80 °C: it slows down to cool off"));
        assert!(w.check(&hot(Some(true), 80.0), &c, 30.0).0.is_empty(), "shown once");
        assert_eq!(w.check(&hot(Some(false), 99.0), &c, 600.0), (vec![], vec![]));
        // It does not tell: the limit counts.
        let mut w = Watch::default();
        assert!(w.check(&hot(None, 90.0), &c, 600.0).0.is_empty());
        let (new, _) = w.check(&hot(None, 96.0), &c, 60.0);
        assert_eq!(new[0].title, "The processor is very hot");
        // Off: quiet.
        let mut c = c;
        c.temperature.on = false;
        assert_eq!(Watch::default().check(&hot(Some(true), 99.0), &c, 600.0), (vec![], vec![]));
    }

    #[test]
    fn each_disk_warns_once_on_its_own() {
        let c = Monitor::default(); // under 5 GB, at once
        let mut w = Watch::default();
        let gb = 1_000_000_000;
        let mut r = Reading { disk_total: 500 * gb, disk_free: 100 * gb, root_total: 50 * gb, root_free: 4 * gb, ..Reading::default() };
        let (new, held) = w.check(&r, &c, 1.0);
        assert_eq!(new.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(), ["disk:/"]);
        assert_eq!(new[0].body, "4.0 GB left on /");
        assert_eq!(held.len(), 1);
        // Home fills up too: only its alert is new.
        r.disk_free = 2 * gb;
        let (new, held) = w.check(&r, &c, 1.0);
        assert_eq!(new.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(), ["disk:home"]);
        assert_eq!(held.len(), 2);
        assert!(w.check(&r, &c, 1.0).0.is_empty(), "sent once");
        // `/` gets space back, then fills again: it warns again, home stays quiet.
        r.root_free = 20 * gb;
        assert!(w.check(&r, &c, 1.0).0.is_empty());
        r.root_free = 3 * gb;
        let (new, _) = w.check(&r, &c, 1.0);
        assert_eq!(new.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(), ["disk:/"]);
    }
}
