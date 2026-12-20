//! Gallery: a few windows of common apps, whether one is under the dock, and
//! the badges apps send.

use super::apps::Finder;
use super::launcher::{Badge, Badges};
use nirikara_core::knobs::{spin, switch};
use nirikara_core::niri::fake;
use nirikara_core::{Observable, Registry, Shell};
use std::cell::Cell;
use std::rc::Rc;

pub fn add(shell: &Rc<Shell>, reg: &mut Registry, cover: &Rc<Observable<bool>>, finder: &Rc<Finder>, badges: &Rc<Observable<Badges>>) {
    let niri = shell.niri.state.clone();
    let set = move |v: f64| {
        let mut s = niri.get();
        s.windows = fake::windows(v as usize);
        niri.update(s);
    };
    reg.gallery_row("shell", "Dock", &spin("Open Windows", 0.0, 8.0, 1.0, 3.0, set));
    let c = cover.clone();
    reg.gallery_row("shell", "Dock", &switch("A Window Has the Focus", false, move |on| c.update(on)));
    // The count goes on the first fake app (Files), the progress on the second one (Firefox).
    let fakes = Rc::new(Fakes { finder: finder.clone(), badges: badges.clone(), count: Cell::new(0), progress: Cell::new(0) });
    let f = fakes.clone();
    reg.gallery_row("shell", "Dock", &spin("Badge Count", 0.0, 200.0, 1.0, 0.0, move |v| f.set(Some(v as i64), None)));
    let f = fakes.clone();
    reg.gallery_row("shell", "Dock", &spin("Progress (%)", 0.0, 100.0, 5.0, 0.0, move |v| f.set(None, Some(v as i64))));
    reg.gallery_story("Dock: badge and progress", move |_| fakes.set(Some(3), Some(40)));
}

struct Fakes {
    finder: Rc<Finder>,
    badges: Rc<Observable<Badges>>,
    count: Cell<i64>,
    /// In percent; 0 hides the bar.
    progress: Cell<i64>,
}

impl Fakes {
    fn set(&self, count: Option<i64>, progress: Option<i64>) {
        if let Some(c) = count {
            self.count.set(c);
        }
        if let Some(p) = progress {
            self.progress.set(p);
        }
        let mut all = Badges::new();
        let mut put = |app_id: &str, badge: Badge| {
            let key = self.finder.find(app_id).and_then(|a| gtk::prelude::AppInfoExt::id(&a)).map(|s| s.to_string());
            all.insert(key.unwrap_or_else(|| format!("window:{app_id}")), badge);
        };
        if self.count.get() > 0 {
            put(fake::APPS[0], Badge { count: self.count.get(), count_visible: true, ..Default::default() });
        }
        if self.progress.get() > 0 {
            put(fake::APPS[1], Badge { progress: self.progress.get() as f64 / 100.0, progress_visible: true, ..Default::default() });
        }
        self.badges.update(all);
    }
}
