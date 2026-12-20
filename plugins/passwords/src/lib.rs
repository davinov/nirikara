//! A nirikara plugin: types a login from your password manager in the focused
//! app, like autofill on a phone.
//!
//! Its island page opens with a shortcut (`plugin.passwords`). It lists the
//! logins, with the ones that fit the focused window first. A pick types the
//! username, Tab and the password with `wtype`. They are read only then, and go
//! to `wtype` on its standard input: never through the clipboard or a command line.
//!
//! Proton Pass is the only password manager for now (see `proton.rs`). Another
//! one would add a module with the same two functions: `logins` and `secrets`.
//! In the gallery, nothing runs: the knobs set fake logins and errors.

mod proton;

use adw::prelude::*;
use gtk::glib::{self, subclass::prelude::*};
use gtk::gio;
use nirikara_plugin::{Extension, Point, implement, is_gallery};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::{Rc, Weak};
use std::time::Duration;

/// The page's app action: the plugin's module id.
const PAGE: &str = "plugin.passwords";

#[derive(Clone, Debug, PartialEq)]
pub struct Login {
    id: String,
    /// The vault's id.
    share: String,
    title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// A program the plugin needs is not installed.
    Missing(&'static str),
    LoggedOut,
    Failed(String),
}

#[derive(Clone, PartialEq)]
enum State {
    Loading,
    Ready(Vec<Login>),
    Error(Error),
}

/// The focused window, to put its logins first, and to type only in it.
#[derive(Default)]
struct Window {
    /// niri's window id. None when no window has the focus.
    id: Option<u64>,
    app_id: String,
    title: String,
}

/// How well a login fits the window: 2 for its app, 1 for its title (the page
/// in a browser), 0 for neither.
fn fit(login: &Login, window: &Window) -> u8 {
    let app = window.app_id.rsplit('.').next().unwrap_or_default().to_lowercase();
    let name = login.title.to_lowercase();
    // Short names ("x", "go") would match almost any window.
    if name.len() < 3 {
        0
    } else if !app.is_empty() && (name.contains(&app) || app.contains(&name)) {
        2
    } else if window.title.to_lowercase().contains(&name) {
        1
    } else {
        0
    }
}

/// The logins that match `query`, the ones that fit the window first.
fn ranked<'a>(logins: &'a [Login], window: &Window, query: &str) -> Vec<&'a Login> {
    let query = query.trim().to_lowercase();
    let mut hits: Vec<&Login> = logins
        .iter()
        .filter(|l| l.title.to_lowercase().contains(&query))
        .collect();
    hits.sort_by_key(|l| (std::cmp::Reverse(fit(l, window)), l.title.to_lowercase()));
    hits
}

async fn logins() -> Result<Vec<Login>, Error> {
    if is_gallery() {
        return GALLERY.with(|g| g.borrow().clone());
    }
    proton::logins().await
}

async fn secrets(login: &Login) -> Result<(String, String), Error> {
    if is_gallery() {
        return Ok(("ada".into(), "gallery".into()));
    }
    proton::secrets(login).await
}

/// The focused window, from niri.
async fn focused() -> Window {
    if is_gallery() {
        return Window { id: Some(1), app_id: "com.slack.Slack".into(), title: "Slack".into() };
    }
    let flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE;
    let argv = ["niri", "msg", "--json", "focused-window"].map(std::ffi::OsStr::new);
    let Ok(proc) = gio::Subprocess::newv(&argv, flags) else { return Window::default() };
    let Ok((Some(out), _)) = proc.communicate_utf8_future(None).await else { return Window::default() };
    let v: serde_json::Value = serde_json::from_str(&out).unwrap_or_default();
    let text = |k: &str| v.get(k).and_then(|s| s.as_str()).unwrap_or_default().to_string();
    Window { id: v.get("id").and_then(|i| i.as_u64()), app_id: text("app_id"), title: text("title") }
}

/// A window of the shell has the keyboard, so `wtype` would type in it.
fn shell_has_keyboard() -> bool {
    gtk::Window::list_toplevels().into_iter().filter_map(|w| w.downcast::<gtk::Window>().ok()).any(|w| w.is_active())
}

/// Types `text` in the focused window, from `wtype`'s standard input.
async fn type_text(text: String) -> Result<(), Error> {
    if is_gallery() {
        eprintln!("passwords: type a login (gallery: nothing typed)");
        return Ok(());
    }
    if glib::find_program_in_path("wtype").is_none() {
        return Err(Error::Missing("wtype"));
    }
    let argv = ["wtype", "-"].map(std::ffi::OsStr::new);
    let flags = gio::SubprocessFlags::STDIN_PIPE | gio::SubprocessFlags::STDERR_SILENCE;
    let proc = gio::Subprocess::newv(&argv, flags).map_err(|e| Error::Failed(e.to_string()))?;
    proc.communicate_future(Some(&glib::Bytes::from_owned(text))).await.map_err(|e| Error::Failed(e.to_string()))?;
    Ok(())
}

/// Opens or closes the page.
fn toggle_page() {
    if let Some(shell) = gio::Application::default() {
        shell.activate_action(PAGE, None);
    }
}

thread_local! {
    /// What the gallery's fake password manager answers. The knobs change it.
    static GALLERY: RefCell<Result<Vec<Login>, Error>> = RefCell::new(Ok(gallery_logins()));
    /// The pages, one per screen.
    static PAGES: RefCell<Vec<Weak<Page>>> = RefCell::default();
    /// The last logins read, shared by the pages: reading takes seconds, so a
    /// page shows them at once, and reads them again meanwhile.
    static STATE: RefCell<State> = const { RefCell::new(State::Loading) };
}

/// Reads the logins again, and shows them on every page.
fn refresh() {
    glib::spawn_future_local(async {
        let state = match logins().await {
            Ok(l) => State::Ready(l),
            Err(e) => State::Error(e),
        };
        set_state(state);
    });
}

fn set_state(state: State) {
    STATE.with(|s| s.replace(state));
    PAGES.with(|p| p.borrow().iter().filter_map(Weak::upgrade).for_each(|p| p.show()));
}

fn gallery_logins() -> Vec<Login> {
    ["GitHub", "Proton", "Slack", "Steam", "Figma"]
        .iter()
        .enumerate()
        .map(|(i, title)| Login { id: i.to_string(), share: "gallery".into(), title: title.to_string() })
        .collect()
}

struct Page {
    root: gtk::Box,
    search: gtk::SearchEntry,
    list: gtk::ListBox,
    scroll: gtk::ScrolledWindow,
    status: adw::StatusPage,
    spinner: adw::Spinner,
    window: RefCell<Window>,
    /// The logins shown, by row.
    shown: RefCell<Vec<Login>>,
    /// How many times the page opened: a pick types only if the page did not
    /// close or open again while it read the secrets.
    opened: Cell<u32>,
    /// A pick is reading the secrets: other picks wait for it.
    busy: Cell<bool>,
}

impl Page {
    fn new() -> Rc<Page> {
        let search = gtk::SearchEntry::builder().placeholder_text("Search logins").hexpand(true).build();
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).css_classes(["boxed-list"]).build();
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(420)
            .child(&list)
            .build();
        let status = adw::StatusPage::builder().css_classes(["compact"]).visible(false).build();
        let spinner = adw::Spinner::builder().height_request(32).margin_top(24).margin_bottom(24).build();
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(10)
            .width_request(420)
            .css_classes(["island-page", "panel"])
            .build();
        root.append(&search);
        root.append(&scroll);
        root.append(&status);
        root.append(&spinner);
        let page = Rc::new(Page {
            root,
            search,
            list,
            scroll,
            status,
            spinner,
            window: RefCell::default(),
            shown: RefCell::default(),
            opened: Cell::new(0),
            busy: Cell::new(false),
        });
        PAGES.with(|p| p.borrow_mut().push(Rc::downgrade(&page)));

        let weak = Rc::downgrade(&page);
        page.search.connect_search_changed(move |_| weak.upgrade().into_iter().for_each(|p| p.show()));
        let weak = Rc::downgrade(&page);
        page.search.connect_activate(move |_| {
            let Some(p) = weak.upgrade() else { return };
            let index = p.list.selected_row().map_or(0, |r| r.index());
            p.pick(index, true);
        });
        let weak = Rc::downgrade(&page);
        page.list.connect_row_activated(move |_, r| weak.upgrade().into_iter().for_each(|p| p.pick(r.index(), true)));
        arrow_keys(&page.search, &page.list, &page.scroll);
        // Each time the page opens: an empty search, and fresh logins.
        let weak = Rc::downgrade(&page);
        page.root.connect_map(move |_| {
            let Some(p) = weak.upgrade() else { return };
            p.opened.set(p.opened.get() + 1);
            p.search.set_text("");
            p.search.grab_focus();
            p.load();
        });
        page.show();
        page
    }

    /// Reads the focused window and the logins again. The last logins show meanwhile.
    fn load(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let window = focused().await;
            if let Some(p) = weak.upgrade() {
                p.window.replace(window);
                p.show();
            }
        });
        refresh();
    }

    fn show(self: &Rc<Self>) {
        let state = STATE.with(|s| s.borrow().clone());
        self.spinner.set_visible(state == State::Loading || self.busy.get());
        let (logins, error) = match state {
            State::Ready(l) => (l, None),
            State::Error(e) => (Vec::new(), Some(e)),
            State::Loading => (Vec::new(), None),
        };
        let hits: Vec<Login> = ranked(&logins, &self.window.borrow(), &self.search.text()).into_iter().cloned().collect();
        self.list.remove_all();
        for login in &hits {
            self.list.append(&self.row(login));
        }
        self.list.select_row(self.list.row_at_index(0).as_ref());
        self.scroll.set_visible(!hits.is_empty());
        self.search.set_visible(error.is_none());
        let message = match error {
            Some(e) => Some(describe(&e)),
            None if self.spinner.is_visible() || !hits.is_empty() => None,
            None if logins.is_empty() => Some(("dialog-password-symbolic", "No Logins".into(), "Your password manager has no logins yet.".into())),
            None => Some(("system-search-symbolic", "No Results".into(), String::new())),
        };
        self.status.set_visible(message.is_some());
        if let Some((icon, title, text)) = message {
            self.status.set_icon_name(Some(icon));
            self.status.set_title(&title);
            self.status.set_description(Some(&text));
        }
        self.shown.replace(hits);
    }

    /// A row: the login's name, and a button to type the password only.
    fn row(self: &Rc<Self>, login: &Login) -> adw::ActionRow {
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&login.title))
            .activatable(true)
            .build();
        row.add_prefix(&gtk::Image::from_icon_name("dialog-password-symbolic"));
        let only = gtk::Button::builder()
            .icon_name("input-keyboard-symbolic")
            .tooltip_text("Type the Password Only")
            .valign(gtk::Align::Center)
            .css_classes(["flat", "circular"])
            .build();
        only.update_property(&[gtk::accessible::Property::Label("Type the Password Only")]);
        let (weak, r) = (Rc::downgrade(self), row.downgrade());
        only.connect_clicked(move |_| {
            if let (Some(p), Some(r)) = (weak.upgrade(), r.upgrade()) {
                p.pick(r.index(), false);
            }
        });
        row.add_suffix(&only);
        row
    }

    /// The page is open. While the island closes it, it stays mapped a bit
    /// longer, for the animation: only the island's stack knows.
    fn is_shown(&self) -> bool {
        let stack = self.root.ancestor(gtk::Stack::static_type()).and_downcast::<gtk::Stack>();
        let page = stack.and_then(|s| s.visible_child());
        self.root.is_mapped() && page.is_none_or(|c| c == self.root || self.root.is_ancestor(&c))
    }

    /// Types the login of row `index`: the username, Tab, then the password.
    /// With `user` false, the password only. Nothing is typed if the page
    /// closes (Escape) or opens again before the secrets are read, or if
    /// another window has the focus when it would type.
    fn pick(self: &Rc<Self>, index: i32, user: bool) {
        if self.busy.get() {
            return;
        }
        let Some(login) = usize::try_from(index).ok().and_then(|i| self.shown.borrow().get(i).cloned()) else { return };
        let (weak, opened) = (Rc::downgrade(self), self.opened.get());
        self.busy.set(true);
        self.spinner.set_visible(true);
        glib::spawn_future_local(async move {
            let read = secrets(&login).await;
            let Some(p) = weak.upgrade() else { return };
            p.busy.set(false);
            p.spinner.set_visible(false);
            let result = match read {
                Ok(_) if !p.is_shown() || p.opened.get() != opened => return,
                Ok((username, password)) => {
                    // The page closes, and niri gives the keyboard back to the window.
                    toggle_page();
                    // Keys typed while the island closes get lost: wait until the
                    // page is gone and the island has lost the keyboard, then for
                    // niri to settle the window's focus. Under 1 s, the password
                    // got lost after the Tab in 2 of 3 headless runs.
                    // shortcut: polls, then a fixed 1 s; wait on a focus event if the shell gets one.
                    let island = p.root.root().and_downcast::<gtk::Window>();
                    for _ in 0..40 {
                        if !p.root.is_mapped() && !island.as_ref().is_some_and(|w| w.is_active()) {
                            break;
                        }
                        glib::timeout_future(Duration::from_millis(50)).await;
                    }
                    glib::timeout_future(Duration::from_millis(1000)).await;
                    // A shell page took the keyboard meanwhile (this one again, or
                    // the launcher): the keys would go to its search.
                    if p.is_shown() || shell_has_keyboard() {
                        return;
                    }
                    // The user went to another window meanwhile: the keys
                    // could land in a chat or a terminal.
                    let target = p.window.borrow().id;
                    if target.is_none() || focused().await.id != target {
                        return;
                    }
                    let text = if user && !username.is_empty() { format!("{username}\t{password}") } else { password };
                    type_text(text).await
                }
                Err(e) => Err(e),
            };
            if let Err(e) = result {
                // Shown now, or the next time the page opens, until it loads again.
                set_state(State::Error(e));
            }
        });
    }
}

/// An error's icon, title and advice.
fn describe(e: &Error) -> (&'static str, String, String) {
    match e {
        Error::Missing("pass-cli") => (
            "dialog-password-symbolic",
            "Proton Pass Is Not Installed".into(),
            "Install the Proton Pass command line tool (pass-cli), then log in with “pass-cli login” in a terminal.".into(),
        ),
        Error::Missing(program) => ("dialog-warning-symbolic", format!("{program} Is Not Installed"), format!("Install {program} to type logins.")),
        Error::LoggedOut => (
            "system-lock-screen-symbolic",
            "Logged Out".into(),
            "Log in to Proton Pass with “pass-cli login” in a terminal.".into(),
        ),
        Error::Failed(why) => ("dialog-warning-symbolic", "Could Not Read the Logins".into(), why.clone()),
    }
}

/// Up and Down move the list's selection while the search keeps the focus.
/// A copy of the shell's own helper: plugins do not link the shell.
fn arrow_keys(entry: &gtk::SearchEntry, list: &gtk::ListBox, scroll: &gtk::ScrolledWindow) {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let (list, scroll) = (list.clone(), scroll.clone());
    keys.connect_key_pressed(move |_, key, _, _| {
        let step = match key {
            gtk::gdk::Key::Down => 1,
            gtk::gdk::Key::Up => -1,
            _ => return glib::Propagation::Proceed,
        };
        let i = list.selected_row().map_or(0, |r| r.index() + step);
        if let Some(r) = list.row_at_index(i) {
            list.select_row(Some(&r));
            if let Some(b) = r.compute_bounds(&list) {
                scroll.vadjustment().clamp_page(b.y().into(), (b.y() + b.height()).into());
            }
        }
        glib::Propagation::Stop
    });
    entry.add_controller(keys);
}

mod page_imp {
    use super::*;

    #[derive(Default)]
    pub struct PasswordsPage;

    #[glib::object_subclass]
    impl ObjectSubclass for PasswordsPage {
        const NAME: &'static str = "PasswordsPage";
        type Type = super::PasswordsPage;
    }

    impl ObjectImpl for PasswordsPage {
        /// The plugin starts: read the logins now, so the first open is quick.
        fn constructed(&self) {
            self.parent_constructed();
            refresh();
        }
    }
}

glib::wrapper! {
    pub struct PasswordsPage(ObjectSubclass<page_imp::PasswordsPage>);
}

impl Extension for PasswordsPage {
    fn create(&self) -> gtk::Widget {
        let page = Page::new();
        let root = page.root.clone();
        // SAFETY: only this plugin reads the key, and never as another type. The page lives as long as its widget.
        unsafe { root.set_data("passwords-page", page) };
        root.upcast()
    }
}

mod knobs_imp {
    use super::*;

    #[derive(Default)]
    pub struct PasswordsKnobs;

    #[glib::object_subclass]
    impl ObjectSubclass for PasswordsKnobs {
        const NAME: &'static str = "PasswordsKnobs";
        type Type = super::PasswordsKnobs;
    }

    impl ObjectImpl for PasswordsKnobs {}
}

glib::wrapper! {
    pub struct PasswordsKnobs(ObjectSubclass<knobs_imp::PasswordsKnobs>);
}

/// The gallery's states, by name.
const GALLERY_STATES: [&str; 5] = ["Logins", "No Logins", "Logged Out", "Not Installed", "Error"];

impl Extension for PasswordsKnobs {
    fn create(&self) -> gtk::Widget {
        let row = adw::ComboRow::builder()
            .title("Password Manager")
            .subtitle("Password Manager plugin")
            .model(&gtk::StringList::new(&GALLERY_STATES))
            .build();
        row.connect_selected_notify(|r| {
            let state = match r.selected() {
                0 => Ok(gallery_logins()),
                1 => Ok(Vec::new()),
                2 => Err(Error::LoggedOut),
                3 => Err(Error::Missing("pass-cli")),
                _ => Err(Error::Failed("Error: could not reach the Proton servers".into())),
            };
            GALLERY.with(|g| drop(g.replace(state)));
            refresh();
        });
        row.upcast()
    }
}

/// libpeas calls it when it loads the plugin.
///
/// # Safety
/// Called by libpeas only, with its PeasObjectModule.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn peas_register_types(module: *mut c_void) {
    unsafe {
        implement::<PasswordsPage>(module, Point::IslandPage);
        implement::<PasswordsKnobs>(module, Point::GalleryKnobs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login(title: &str) -> Login {
        Login { id: title.into(), share: "s".into(), title: title.into() }
    }

    #[test]
    fn puts_the_focused_app_first() {
        let logins = [login("GitHub"), login("Steam"), login("Slack")];
        let app = Window { app_id: "com.slack.Slack".into(), title: "general".into(), ..Window::default() };
        assert_eq!(ranked(&logins, &app, "")[0].title, "Slack");
        let browser = Window { app_id: "org.mozilla.firefox".into(), title: "Sign in to GitHub — Mozilla Firefox".into(), ..Window::default() };
        assert_eq!(ranked(&logins, &browser, "")[0].title, "GitHub");
        // Then by name.
        let none = Window::default();
        let titles: Vec<&str> = ranked(&logins, &none, "").iter().map(|l| l.title.as_str()).collect();
        assert_eq!(titles, ["GitHub", "Slack", "Steam"]);
    }

    #[test]
    fn searches_titles() {
        let logins = [login("GitHub"), login("Work Slack"), login("X")];
        let none = Window::default();
        assert_eq!(ranked(&logins, &none, "slack")[0].title, "Work Slack");
        assert_eq!(ranked(&logins, &none, " GIT ").len(), 1);
        // A short title never counts as a fit.
        let x = Window { app_id: "x".into(), title: "x".into(), ..Window::default() };
        assert_eq!(fit(&logins[2], &x), 0);
    }
}
