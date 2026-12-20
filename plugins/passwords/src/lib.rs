//! A nirikara plugin: types a login from your password manager in the focused
//! app, like autofill on a phone.
//!
//! Its island page opens with a shortcut (`plugin.passwords`). It lists the
//! logins, with the ones that fit the focused window first. A pick types the
//! username, Tab and the password with `wtype`. The password goes to `wtype`
//! on its standard input: never through the clipboard or a command line.
//!
//! Proton Pass is the only password manager for now (see `proton.rs`). Another
//! one would add a module with the same two functions: `logins` and `password`.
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
    /// The username, else the email. Empty when the login has neither.
    username: String,
    urls: Vec<String>,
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

/// The focused window, to put its logins first.
#[derive(Default)]
struct Window {
    app_id: String,
    title: String,
}

/// The main part of a host: "github" for "https://www.github.com/login".
/// shortcut: wrong for two-part endings like "co.uk"; use the public suffix list if it matters.
fn host_name(url: &str) -> Option<&str> {
    let host = url.split("://").last()?.split(['/', ':', '?']).next()?;
    let labels: Vec<&str> = host.split('.').collect();
    labels.len().checked_sub(2).map(|i| labels[i]).or(labels.first().copied()).filter(|s| !s.is_empty())
}

/// How well a login fits the window: 2 for its app, 1 for its title (the page
/// in a browser), 0 for neither.
fn fit(login: &Login, window: &Window) -> u8 {
    let app = window.app_id.rsplit('.').next().unwrap_or_default().to_lowercase();
    let title = window.title.to_lowercase();
    let mut names: Vec<String> = login.urls.iter().filter_map(|u| host_name(u)).map(str::to_lowercase).collect();
    names.push(login.title.to_lowercase());
    // Short names ("x", "go") would match almost any window.
    let names = names.iter().filter(|n| n.len() >= 3);
    if !app.is_empty() && names.clone().any(|n| n.contains(&app) || app.contains(n.as_str())) {
        2
    } else if names.clone().any(|n| title.contains(n.as_str())) {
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
        .filter(|l| {
            query.is_empty()
                || l.title.to_lowercase().contains(&query)
                || l.username.to_lowercase().contains(&query)
                || l.urls.iter().any(|u| u.to_lowercase().contains(&query))
        })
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

async fn password(login: &Login) -> Result<String, Error> {
    if is_gallery() {
        return Ok("gallery".into());
    }
    proton::password(login).await
}

/// The focused window, from niri.
async fn focused() -> Window {
    if is_gallery() {
        return Window { app_id: "com.slack.Slack".into(), title: "Slack".into() };
    }
    let flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE;
    let argv = ["niri", "msg", "--json", "focused-window"].map(std::ffi::OsStr::new);
    let Ok(proc) = gio::Subprocess::newv(&argv, flags) else { return Window::default() };
    let Ok((Some(out), _)) = proc.communicate_utf8_future(None).await else { return Window::default() };
    let v: serde_json::Value = serde_json::from_str(&out).unwrap_or_default();
    let text = |k: &str| v.get(k).and_then(|s| s.as_str()).unwrap_or_default().to_string();
    Window { app_id: text("app_id"), title: text("title") }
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
    /// The open pages: the knobs refresh them.
    static PAGES: RefCell<Vec<Weak<Page>>> = RefCell::default();
}

fn gallery_logins() -> Vec<Login> {
    let login = |id: &str, title: &str, username: &str, url: &str| Login {
        id: id.into(),
        share: "gallery".into(),
        title: title.into(),
        username: username.into(),
        urls: vec![url.into()],
    };
    vec![
        login("1", "GitHub", "ada", "https://github.com/login"),
        login("2", "Proton", "ada@proton.me", "https://account.proton.me"),
        login("3", "Slack", "ada@example.com", "https://example.slack.com"),
        login("4", "Steam", "ada_l", "https://store.steampowered.com"),
        login("5", "Figma", "ada@example.com", "https://www.figma.com"),
    ]
}

struct Page {
    root: gtk::Box,
    search: gtk::SearchEntry,
    list: gtk::ListBox,
    scroll: gtk::ScrolledWindow,
    status: adw::StatusPage,
    spinner: adw::Spinner,
    state: RefCell<State>,
    window: RefCell<Window>,
    /// The logins shown, by row.
    shown: RefCell<Vec<Login>>,
    /// Grows each time the page closes: a pick that started before then stops.
    closed: Cell<u32>,
    /// A login is being typed: the other picks wait for it.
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
            state: RefCell::new(State::Loading),
            window: RefCell::default(),
            shown: RefCell::default(),
            closed: Cell::new(0),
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
            p.search.set_text("");
            p.search.grab_focus();
            p.load();
        });
        let weak = Rc::downgrade(&page);
        page.root.connect_unmap(move |_| {
            let Some(p) = weak.upgrade() else { return };
            p.closed.set(p.closed.get() + 1);
            p.spinner.set_visible(false);
        });
        page.show();
        page
    }

    /// Reads the window and the logins again. The old list shows meanwhile.
    fn load(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let window = focused().await;
            let state = match logins().await {
                Ok(l) => State::Ready(l),
                Err(e) => State::Error(e),
            };
            if let Some(p) = weak.upgrade() {
                p.window.replace(window);
                p.state.replace(state);
                p.show();
            }
        });
    }

    fn show(self: &Rc<Self>) {
        let state = self.state.borrow().clone();
        self.spinner.set_visible(state == State::Loading);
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

    /// A row: the login's name and username, and a button to type the password only.
    fn row(self: &Rc<Self>, login: &Login) -> adw::ActionRow {
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&login.title))
            .subtitle(glib::markup_escape_text(&login.username))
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

    /// Types the login of row `index`: the username, Tab, then the password.
    /// With `user` false, the password only.
    fn pick(self: &Rc<Self>, index: i32, user: bool) {
        if self.busy.get() {
            return;
        }
        let Some(login) = usize::try_from(index).ok().and_then(|i| self.shown.borrow().get(i).cloned()) else { return };
        let weak = Rc::downgrade(self);
        let closed = self.closed.get();
        self.busy.set(true);
        self.spinner.set_visible(true);
        glib::spawn_future_local(async move {
            let pass = password(&login).await;
            let Some(p) = weak.upgrade() else { return };
            // The page closed meanwhile: type nothing, and keep it closed.
            if p.closed.get() != closed {
                p.busy.set(false);
                return;
            }
            let result = match pass {
                Ok(pass) => {
                    // The page closes, and niri gives the keyboard back to the window.
                    toggle_page();
                    drop(p);
                    // shortcut: a fixed wait for the focus, like the emoji picker; wait on a focus event if it types too early.
                    glib::timeout_future(Duration::from_millis(150)).await;
                    let text = if user && !login.username.is_empty() { format!("{}\t{pass}", login.username) } else { pass };
                    type_text(text).await
                }
                Err(e) => Err(e),
            };
            let Some(p) = weak.upgrade() else { return };
            p.busy.set(false);
            p.spinner.set_visible(false);
            if let Err(e) = result {
                // Shown the next time the page opens, until it loads again.
                p.state.replace(State::Error(e));
                p.show();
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

    impl ObjectImpl for PasswordsPage {}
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
            PAGES.with(|p| p.borrow().iter().filter_map(Weak::upgrade).for_each(|p| p.load()));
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

    fn login(title: &str, url: &str) -> Login {
        Login { id: title.into(), share: "s".into(), title: title.into(), username: "ada".into(), urls: vec![url.into()] }
    }

    #[test]
    fn finds_the_main_part_of_a_host() {
        assert_eq!(host_name("https://www.github.com/login"), Some("github"));
        assert_eq!(host_name("example.slack.com"), Some("slack"));
        assert_eq!(host_name("localhost:8080"), Some("localhost"));
        assert_eq!(host_name(""), None);
    }

    #[test]
    fn puts_the_focused_app_first() {
        let logins = [login("GitHub", "https://github.com"), login("Steam", "https://store.steampowered.com"), login("Slack", "https://x.slack.com")];
        let app = Window { app_id: "com.slack.Slack".into(), title: "general".into() };
        assert_eq!(ranked(&logins, &app, "")[0].title, "Slack");
        let browser = Window { app_id: "org.mozilla.firefox".into(), title: "Sign in to GitHub — Mozilla Firefox".into() };
        assert_eq!(ranked(&logins, &browser, "")[0].title, "GitHub");
        // Then by name.
        let none = Window::default();
        let titles: Vec<&str> = ranked(&logins, &none, "").iter().map(|l| l.title.as_str()).collect();
        assert_eq!(titles, ["GitHub", "Slack", "Steam"]);
    }

    #[test]
    fn searches_titles_usernames_and_urls() {
        let logins = [login("GitHub", "https://github.com"), login("Work", "https://x.slack.com")];
        let none = Window::default();
        assert_eq!(ranked(&logins, &none, "slack")[0].title, "Work");
        assert_eq!(ranked(&logins, &none, " GIT ").len(), 1);
        assert_eq!(ranked(&logins, &none, "ada").len(), 2);
    }
}
