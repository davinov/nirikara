//! When to warn: each rule must hold for its time before its alert shows, and
//! an alert shows once, until its cause goes away.

use super::sample::Reading;
use nirikara_config::Monitor;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub struct Alert {
    /// "app:<name>", "memory", "temperature" or "disk".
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
        if let Some(t) = r.temp.filter(|t| c.temperature.on && *t >= c.temperature.limit) {
            holding.push((plain("temperature", "The processor is very hot", format!("{t:.0} °C: it may slow down")), &c.temperature));
        }
        if c.disk.on && r.disk_total > 0 && gb(r.disk_free) < c.disk.limit {
            holding.push((plain("disk", "Disk almost full", format!("{:.1} GB left", gb(r.disk_free))), &c.disk));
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
        assert_eq!((new[0].key.as_str(), held[0].key.as_str()), ("disk", "disk"));
    }
}
