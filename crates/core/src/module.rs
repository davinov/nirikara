//! The module API. A module is one feature (network, sound, the launcher…):
//! it starts its service and registers the pieces it adds to the shell.
//! Pieces shown on every screen are factories: each island calls them once.

use crate::island::Island;
use crate::layer::Side;
use crate::prefs::Prefs;
use crate::shell::Shell;
use gtk::gdk;
use gtk::prelude::*;
use std::rc::{Rc, Weak};

/// One feature of the shell.
#[derive(Clone, Copy)]
pub struct Module {
    /// Stable name, used in `[modules] disabled`.
    pub id: &'static str,
    pub title: &'static str,
    /// A symbolic icon name, for the settings app's sidebar.
    pub icon: &'static str,
    /// One sentence on what the module adds, for its settings page.
    pub description: &'static str,
    /// Shell and gallery: starts the service and registers the UI pieces.
    pub start: fn(&Rc<Shell>, &mut Registry),
    /// Settings app: the module's options. No service runs there.
    pub prefs: fn(&mut Prefs),
}

/// Given to each factory: the screen the piece is built for.
#[derive(Clone)]
pub struct Ctx {
    pub shell: Rc<Shell>,
    pub island: Weak<Island>,
    /// The screen's connector name. `None` in the gallery.
    pub connector: Option<String>,
}

impl Ctx {
    /// A callback that opens a quick-settings sub-page (`"main"` goes back).
    pub fn quick_page_opener(&self, name: &'static str) -> impl Fn() + 'static {
        let island = self.island.clone();
        move || {
            if let Some(i) = island.upgrade() {
                i.open_quick(name);
            }
        }
    }

    pub fn collapse(&self) {
        if let Some(i) = self.island.upgrade() {
            i.collapse();
        }
    }

    pub fn show(&self, page: &str) {
        if let Some(i) = self.island.upgrade() {
            i.show(page);
        }
    }
}

// Rc, not Box: the shell merges the modules' registries into one, by cloning.
pub type Make = Rc<dyn Fn(&Ctx) -> gtk::Widget>;
pub type Story = Rc<dyn Fn(&Island)>;
type ScreenWindows = Rc<dyn Fn(&gdk::Monitor) -> Vec<gtk::Window>>;
type Run = Rc<dyn Fn()>;

/// An island page, like the launcher or the calendar.
pub struct Page {
    pub widget: gtk::Widget,
    /// Called each time the page opens, to reset it.
    pub on_show: Option<Box<dyn Fn()>>,
    /// Called each time the page closes, for any reason (Escape, another page).
    pub on_hide: Option<Box<dyn Fn()>>,
}

#[derive(Clone)]
pub(crate) struct PageDef {
    pub name: &'static str,
    /// Interactive pages take the keyboard and stay open; the others
    /// (a notification popup) close by themselves and never cover them.
    pub interactive: bool,
    /// Modal pages dim every screen and do not close on a click outside.
    pub modal: bool,
    pub make: Rc<dyn Fn(&Ctx) -> Page>,
}

/// A shell page or action that the launcher finds, like "Bluetooth" or "Suspend".
#[derive(Clone)]
pub struct Entry {
    pub title: &'static str,
    /// More words that find it, like "wifi wlan". Lowercase.
    pub keywords: &'static str,
    /// A symbolic icon name.
    pub icon: &'static str,
    /// The second line of the result: what it does, or "On" and "Off" for a toggle.
    /// `None` hides the entry, for a device that is missing now.
    pub describe: Rc<dyn Fn() -> Option<String>>,
    /// Runs it. The launcher has closed the island before.
    pub run: Rc<dyn Fn(&Ctx)>,
}

/// A module's style sheet. Make it with [`css!`](crate::css).
#[derive(Clone, Copy)]
pub struct Css {
    pub text: &'static str,
    /// The source file, for the gallery's live reload.
    pub path: &'static str,
}

/// `css!("network/style.css")`: a style sheet next to the module's code.
#[macro_export]
macro_rules! css {
    ($file:literal) => {
        $crate::module::Css {
            text: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/", $file)),
            path: concat!(env!("CARGO_MANIFEST_DIR"), "/src/", $file),
        }
    };
}

/// Gallery-only pieces: knobs and stories.
#[derive(Default, Clone)]
pub struct Gallery {
    /// (tab, group, row): a knob in the gallery's side panel.
    /// Group "" is the hardware group.
    pub rows: Vec<(&'static str, &'static str, gtk::Widget)>,
    pub stories: Vec<(&'static str, Story)>,
    pub stage_background: Option<Rc<dyn Fn() -> gtk::Widget>>,
}

/// Every piece the modules add, in the order they register them.
#[derive(Default, Clone)]
pub struct Registry {
    /// The id of the module this registry is for.
    pub(crate) module: &'static str,
    pub(crate) css: Vec<Css>,
    pub(crate) status_icons: Vec<Make>,
    /// The page a click opens, or `None` when the icon handles its own clicks.
    pub(crate) status_zones: Vec<(Option<&'static str>, Make)>,
    pub(crate) island_items: Vec<Make>,
    pub(crate) clock_badges: Vec<Make>,
    pub(crate) quick_header: Vec<Make>,
    pub(crate) quick_buttons: Vec<Make>,
    pub(crate) quick_sliders: Vec<Make>,
    pub(crate) quick_tiles: Vec<Make>,
    pub(crate) quick_pages: Vec<(&'static str, Make)>,
    pub(crate) pages: Vec<PageDef>,
    /// App actions that run code instead of opening a page (media keys).
    pub(crate) actions: Vec<(&'static str, Run)>,
    /// Pages and actions the launcher finds.
    pub(crate) entries: Vec<Entry>,
    pub wings: Vec<(Side, Make)>,
    /// Items in the shared top-left and top-right wings.
    pub(crate) wing_items: Vec<(Side, Make)>,
    pub(crate) screen_windows: Vec<ScreenWindows>,
    pub gallery: Gallery,
}

impl Registry {
    /// The id of the module being started: a plugin module uses it to find its plugin.
    pub fn module(&self) -> &'static str {
        self.module
    }

    /// One registry with the pieces of all `regs`, in order.
    pub(crate) fn merge<'a>(regs: impl IntoIterator<Item = &'a Registry>) -> Registry {
        let mut all = Registry::default();
        for r in regs {
            all.css.extend(r.css.iter().copied());
            all.status_icons.extend(r.status_icons.iter().cloned());
            all.status_zones.extend(r.status_zones.iter().cloned());
            all.island_items.extend(r.island_items.iter().cloned());
            all.clock_badges.extend(r.clock_badges.iter().cloned());
            all.quick_header.extend(r.quick_header.iter().cloned());
            all.quick_buttons.extend(r.quick_buttons.iter().cloned());
            all.quick_sliders.extend(r.quick_sliders.iter().cloned());
            all.quick_tiles.extend(r.quick_tiles.iter().cloned());
            all.quick_pages.extend(r.quick_pages.iter().cloned());
            all.pages.extend(r.pages.iter().cloned());
            all.actions.extend(r.actions.iter().cloned());
            all.entries.extend(r.entries.iter().cloned());
            all.wings.extend(r.wings.iter().cloned());
            all.wing_items.extend(r.wing_items.iter().cloned());
            all.screen_windows.extend(r.screen_windows.iter().cloned());
            all.gallery.rows.extend(r.gallery.rows.iter().cloned());
            all.gallery.stories.extend(r.gallery.stories.iter().cloned());
            if r.gallery.stage_background.is_some() {
                all.gallery.stage_background = r.gallery.stage_background.clone();
            }
        }
        all
    }

    /// Has pieces inside the island (icons, quick settings, pages).
    pub(crate) fn in_island(&self) -> bool {
        !(self.status_icons.is_empty()
            && self.status_zones.is_empty()
            && self.island_items.is_empty()
            && self.clock_badges.is_empty()
            && self.quick_header.is_empty()
            && self.quick_buttons.is_empty()
            && self.quick_sliders.is_empty()
            && self.quick_tiles.is_empty()
            && self.quick_pages.is_empty()
            && self.pages.is_empty())
    }

    /// Has items in the shared corner wings.
    pub(crate) fn in_corners(&self) -> bool {
        !self.wing_items.is_empty()
    }

    pub fn css(&mut self, css: Css) {
        self.css.push(css);
    }

    /// An icon in the collapsed island, right of the clock. A click opens quick settings.
    pub fn status_icon(&mut self, make: impl Fn(&Ctx) -> gtk::Widget + 'static) {
        self.status_icons.push(Rc::new(make));
    }

    /// An icon between the clock and the status icons, with its own click zone: a
    /// click opens `page`. With `None`, the icon handles its own clicks.
    pub fn status_zone(&mut self, page: Option<&'static str>, make: impl Fn(&Ctx) -> gtk::Widget + 'static) {
        self.status_zones.push((page, Rc::new(make)));
    }

    /// An item at the start of the collapsed island, left of the clock. It
    /// handles its own clicks (the media item opens the media page).
    pub fn island_item(&mut self, make: impl Fn(&Ctx) -> gtk::Widget + 'static) {
        self.island_items.push(Rc::new(make));
    }

    /// A small mark next to the clock. A click opens the calendar.
    pub fn clock_badge(&mut self, make: impl Fn(&Ctx) -> gtk::Widget + 'static) {
        self.clock_badges.push(Rc::new(make));
    }

    /// Quick settings header, left side (the battery).
    pub fn quick_header(&mut self, make: impl Fn(&Ctx) -> gtk::Widget + 'static) {
        self.quick_header.push(Rc::new(make));
    }

    /// A round button in the quick settings header, right side.
    pub fn quick_button(&mut self, make: impl Fn(&Ctx) -> gtk::Widget + 'static) {
        self.quick_buttons.push(Rc::new(make));
    }

    pub fn quick_slider(&mut self, make: impl Fn(&Ctx) -> gtk::Widget + 'static) {
        self.quick_sliders.push(Rc::new(make));
    }

    /// A tile in the grid, two per row. Hidden tiles leave no gap.
    pub fn quick_tile(&mut self, make: impl Fn(&Ctx) -> gtk::Widget + 'static) {
        self.quick_tiles.push(Rc::new(make));
    }

    /// A quick settings sub-page, opened with [`Ctx::quick_page_opener`].
    pub fn quick_page(&mut self, name: &'static str, make: impl Fn(&Ctx) -> gtk::Widget + 'static) {
        self.quick_pages.push((name, Rc::new(make)));
    }

    /// An island page. Interactive pages also get a D-Bus action of the same
    /// name, for keybinds: `gapplication action dev.nirikara.Shell <name>`.
    pub fn page(&mut self, name: &'static str, interactive: bool, make: impl Fn(&Ctx) -> Page + 'static) {
        self.pages.push(PageDef { name, interactive, modal: false, make: Rc::new(make) });
    }

    /// An app action for keybinds, run with `gapplication action dev.nirikara.Shell <name>`.
    pub fn action(&mut self, name: &'static str, f: impl Fn() + 'static) {
        self.actions.push((name, Rc::new(f)));
    }

    /// A launcher result that opens the island page `page`.
    pub fn find_page(&mut self, title: &'static str, keywords: &'static str, icon: &'static str, page: &'static str) {
        self.find(title, keywords, icon, || Some("Open".into()), move |ctx| ctx.show(page));
    }

    /// A launcher result that opens the quick settings sub-page `name`.
    pub fn find_quick_page(&mut self, title: &'static str, keywords: &'static str, icon: &'static str, name: &'static str) {
        self.find(title, keywords, icon, || Some("Open".into()), move |ctx| ctx.quick_page_opener(name)());
    }

    /// A launcher result that turns something on or off. `get` gives the state
    /// now, or `None` to hide the result.
    pub fn find_toggle(
        &mut self,
        title: &'static str,
        keywords: &'static str,
        icon: &'static str,
        get: impl Fn() -> Option<bool> + 'static,
        set: impl Fn(bool) + 'static,
    ) {
        let get = Rc::new(get);
        let g = get.clone();
        let describe = move || g().map(|on| if on { "On" } else { "Off" }.into());
        self.find(title, keywords, icon, describe, move |_| {
            if let Some(on) = get() {
                set(!on);
            }
        });
    }

    /// A launcher result. `describe` gives its second line, or `None` to hide it.
    pub fn find(
        &mut self,
        title: &'static str,
        keywords: &'static str,
        icon: &'static str,
        describe: impl Fn() -> Option<String> + 'static,
        run: impl Fn(&Ctx) + 'static,
    ) {
        self.entries.push(Entry { title, keywords, icon, describe: Rc::new(describe), run: Rc::new(run) });
    }

    /// The launcher results of the running modules.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// A modal island page: while it shows, every screen is dimmed, a click
    /// outside does nothing, and no other page can replace it. Escape closes it.
    pub fn modal_page(&mut self, name: &'static str, make: impl Fn(&Ctx) -> Page + 'static) {
        self.pages.push(PageDef { name, interactive: true, modal: true, make: Rc::new(make) });
    }

    /// An item in the shared wing of a top corner (`TopLeft` or `TopRight`). The
    /// wing shows while one of its items is visible: hide the item when it has
    /// nothing to show.
    pub fn wing_item(&mut self, side: Side, make: impl Fn(&Ctx) -> gtk::Widget + 'static) {
        assert!(crate::wings::CORNERS.contains(&side), "wing items go in a top corner, not {side:?}");
        self.wing_items.push((side, Rc::new(make)));
    }

    /// A wing: a glass pane on its own layer surface. The surface shows while the glass pane is visible.
    /// For a top corner, use [`Self::wing_item`]: those wings are shared.
    pub fn wing(&mut self, side: Side, make: impl Fn(&Ctx) -> gtk::Widget + 'static) {
        self.wings.push((side, Rc::new(make)));
    }

    /// Extra layer windows on each screen (the background).
    pub fn screen_windows(&mut self, make: impl Fn(&gdk::Monitor) -> Vec<gtk::Window> + 'static) {
        self.screen_windows.push(Rc::new(make));
    }

    /// Gallery: a knob in `tab` ("hardware" or "shell"), under `group`.
    pub fn gallery_row(&mut self, tab: &'static str, group: &'static str, row: &impl IsA<gtk::Widget>) {
        self.gallery.rows.push((tab, group, row.clone().upcast()));
    }

    /// Gallery: a story in the sidebar.
    pub fn gallery_story(&mut self, name: &'static str, show: impl Fn(&Island) + 'static) {
        self.gallery.stories.push((name, Rc::new(show)));
    }

    /// Gallery: the stage's wallpaper.
    pub fn stage_background(&mut self, make: impl Fn() -> gtk::Widget + 'static) {
        self.gallery.stage_background = Some(Rc::new(make));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A new island slot needs a line in `in_island`, or the shell does not
    // rebuild the island when its module is turned on or off.
    #[test]
    fn each_island_slot_counts() {
        let slots: Vec<(&str, fn(&mut Registry))> = vec![
            ("status_icon", |r| r.status_icon(|_| unreachable!())),
            ("status_zone", |r| r.status_zone(None, |_| unreachable!())),
            ("island_item", |r| r.island_item(|_| unreachable!())),
            ("clock_badge", |r| r.clock_badge(|_| unreachable!())),
            ("quick_header", |r| r.quick_header(|_| unreachable!())),
            ("quick_button", |r| r.quick_button(|_| unreachable!())),
            ("quick_slider", |r| r.quick_slider(|_| unreachable!())),
            ("quick_tile", |r| r.quick_tile(|_| unreachable!())),
            ("quick_page", |r| r.quick_page("test", |_| unreachable!())),
            ("page", |r| r.page("test", true, |_| unreachable!())),
            ("modal_page", |r| r.modal_page("test", |_| unreachable!())),
        ];
        assert!(!Registry::default().in_island());
        for (name, add) in slots {
            let mut reg = Registry::default();
            add(&mut reg);
            assert!(reg.in_island(), "{name} is missing in in_island");
            let merged = Registry::merge([&Registry::default(), &reg]);
            assert!(merged.in_island(), "{name} is missing in merge");
        }
    }
}
