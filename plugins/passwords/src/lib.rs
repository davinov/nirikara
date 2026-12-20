//! A nirikara plugin: types a login from your password manager in the focused
//! app, like autofill on a phone.
//!
//! Its island page opens with a shortcut (`plugin.passwords`). It lists the
//! logins, with the ones that fit the focused window first. A pick types the
//! username, Tab and the password with `wtype`, on its standard input: never
//! through the clipboard or a command line. For other forms (a one-time code, a
//! custom field), each login's menu copies one of its fields instead: the
//! clipboard marks it secret, and clears it after 30 s. Secrets are read only
//! for the login picked.
//!
//! Proton Pass is the only password manager for now (see `proton.rs`). Another
//! one would add a module with the same functions: `logins`, `secrets` and `fields`.
//! In the gallery, nothing runs: the knobs set fake logins and errors.

mod proton;

use adw::prelude::*;
use gtk::glib::{self, subclass::prelude::*};
use gtk::{gdk, gio};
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

async fn fields(login: &Login) -> Result<Vec<(String, String)>, Error> {
    if is_gallery() {
        let fake = [("Username", "ada"), ("Password", "gallery"), ("One-Time Code", "123456"), ("Recovery Code", "gallery")];
        return Ok(fake.map(|(n, v)| (n.to_string(), v.to_string())).to_vec());
    }
    proton::fields(login).await
}

/// Copies a secret. Its hint asks clipboard histories to skip it. It is cleared
/// after 30 s, unless something else was copied meanwhile.
fn copy_secret(widget: &impl IsA<gtk::Widget>, text: String) {
    if is_gallery() {
        return eprintln!("passwords: copy a field (gallery: nothing copied)");
    }
    let bytes = glib::Bytes::from_owned(text);
    let mut types: Vec<gdk::ContentProvider> =
        ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"].iter().map(|m| gdk::ContentProvider::for_bytes(m, &bytes)).collect();
    types.push(gdk::ContentProvider::for_bytes("x-kde-passwordManagerHint", &glib::Bytes::from_static(b"secret")));
    let provider = gdk::ContentProvider::new_union(&types);
    let clipboard = widget.clipboard();
    if let Err(e) = clipboard.set_content(Some(&provider)) {
        return eprintln!("passwords: copy: {e}");
    }
    glib::timeout_add_seconds_local_once(30, move || {
        if clipboard.content().as_ref() == Some(&provider) {
            let _ = clipboard.set_content(None::<&gdk::ContentProvider>);
        }
    });
}

/// The focused window, from niri.
async fn focused() -> Window {
    if is_gallery() {
        return Window { id: Some(1), app_id: "com.slack.Slack".into(), title: "Slack".into() };
    }
    let flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE;
    let argv = ["niri", "msg", "--json", "windows"].map(std::ffi::OsStr::new);
    let Ok(proc) = gio::Subprocess::newv(&argv, flags) else { return Window::default() };
    let Ok((Some(out), _)) = proc.communicate_utf8_future(None).await else { return Window::default() };
    last_focused(&serde_json::from_str(&out).unwrap_or_default())
}

/// niri's id of the window that has the keyboard now. None when no window has
/// it: a layer surface (a launcher, a lock screen) may have it instead.
async fn focused_now() -> Option<u64> {
    if is_gallery() {
        return Some(1);
    }
    let flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE;
    let argv = ["niri", "msg", "--json", "windows"].map(std::ffi::OsStr::new);
    let proc = gio::Subprocess::newv(&argv, flags).ok()?;
    let (Some(out), _) = proc.communicate_utf8_future(None).await.ok()? else { return None };
    current_focus(&serde_json::from_str(&out).unwrap_or_default())
}

fn current_focus(windows: &serde_json::Value) -> Option<u64> {
    windows.as_array()?.iter().find(|w| w["is_focused"].as_bool() == Some(true))?["id"].as_u64()
}

/// The window that had the focus last. While the island has the keyboard,
/// niri says no window has the focus: its focus time still tells.
fn last_focused(windows: &serde_json::Value) -> Window {
    let time = |w: &serde_json::Value| {
        let t = &w["focus_timestamp"];
        Some((t["secs"].as_u64()?, t["nanos"].as_u64()?))
    };
    let all = windows.as_array().map_or(&[][..], Vec::as_slice);
    let Some(w) = all.iter().filter(|w| time(w).is_some()).max_by_key(|w| time(w)) else { return Window::default() };
    let text = |k: &str| w[k].as_str().unwrap_or_default().to_string();
    Window { id: w["id"].as_u64(), app_id: text("app_id"), title: text("title") }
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
    /// Weak: the root keeps the page (see `create`), so a strong one would keep
    /// both alive after the shell drops the page.
    root: glib::WeakRef<gtk::Box>,
    search: gtk::SearchEntry,
    list: gtk::ListBox,
    scroll: gtk::ScrolledWindow,
    status: adw::StatusPage,
    spinner: adw::Spinner,
    window: RefCell<Window>,
    /// The logins shown, by row.
    shown: RefCell<Vec<Login>>,
    /// The search the shown logins match.
    query: RefCell<String>,
    /// How many times the page opened: a pick types only if the page did not
    /// close or open again while it read the secrets.
    opened: Cell<u32>,
    /// A pick is reading the secrets: other picks wait for it.
    busy: Cell<bool>,
    /// The rows' copy menus: Shift+Enter opens the selected one.
    menus: RefCell<Vec<gtk::MenuButton>>,
    /// The login the user selected (vault and id), kept when the list loads
    /// again. None means the first row.
    selected: RefCell<Option<(String, String)>>,
    /// The list is being built: its selection changes are not the user's.
    building: Cell<bool>,
}

impl Page {
    /// The page and its root widget. The page holds the root only weakly: keep the root.
    fn new() -> (Rc<Page>, gtk::Box) {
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
            root: root.downgrade(),
            search,
            list,
            scroll,
            status,
            spinner,
            window: RefCell::default(),
            shown: RefCell::default(),
            query: RefCell::default(),
            opened: Cell::new(0),
            busy: Cell::new(false),
            menus: RefCell::default(),
            selected: RefCell::default(),
            building: Cell::new(false),
        });
        PAGES.with(|p| p.borrow_mut().push(Rc::downgrade(&page)));

        let weak = Rc::downgrade(&page);
        page.search.connect_search_changed(move |_| {
            let Some(p) = weak.upgrade() else { return };
            // A new search starts on its best match.
            p.selected.replace(None);
            p.show();
        });
        // Remember the login the user selects, to keep it when the logins load again.
        let weak = Rc::downgrade(&page);
        page.list.connect_row_selected(move |_, row| {
            let Some(p) = weak.upgrade() else { return };
            if p.building.get() {
                return;
            }
            let login = row.and_then(|r| usize::try_from(r.index()).ok()).and_then(|i| p.shown.borrow().get(i).cloned());
            p.selected.replace(login.map(|l| (l.share, l.id)));
        });
        let weak = Rc::downgrade(&page);
        page.search.connect_activate(move |_| {
            let Some(p) = weak.upgrade() else { return };
            p.catch_up();
            let index = p.list.selected_row().map_or(0, |r| r.index());
            p.pick(index);
        });
        let weak = Rc::downgrade(&page);
        page.list.connect_row_activated(move |_, r| weak.upgrade().into_iter().for_each(|p| p.pick(r.index())));
        arrow_keys(&page.search, &page.list, &page.scroll);
        // Shift+Enter opens the selected login's copy menu.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&page);
        keys.connect_key_pressed(move |_, key, _, state| {
            let enter = matches!(key, gdk::Key::Return | gdk::Key::KP_Enter);
            let (Some(p), true) = (weak.upgrade(), enter && state.contains(gdk::ModifierType::SHIFT_MASK)) else {
                return glib::Propagation::Proceed;
            };
            p.catch_up();
            let index = p.list.selected_row().map_or(0, |r| r.index());
            if let Some(menu) = usize::try_from(index).ok().and_then(|i| p.menus.borrow().get(i).cloned()) {
                menu.popup();
            }
            glib::Propagation::Stop
        });
        page.search.add_controller(keys);
        // Each time the page opens: an empty search, and fresh logins.
        let weak = Rc::downgrade(&page);
        root.connect_map(move |_| {
            let Some(p) = weak.upgrade() else { return };
            p.opened.set(p.opened.get() + 1);
            p.selected.replace(None);
            p.search.set_text("");
            p.search.grab_focus();
            p.load();
        });
        page.show();
        (page, root)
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

    /// The search runs after a short delay: Enter may come first.
    /// Then show the logins for the text in the entry now.
    fn catch_up(self: &Rc<Self>) {
        let stale = *self.query.borrow() != self.search.text().as_str();
        if stale {
            self.selected.replace(None);
            self.show();
        }
    }

    fn show(self: &Rc<Self>) {
        let state = STATE.with(|s| s.borrow().clone());
        self.query.replace(self.search.text().into());
        self.spinner.set_visible(state == State::Loading || self.busy.get());
        let (logins, error) = match state {
            State::Ready(l) => (l, None),
            State::Error(e) => (Vec::new(), Some(e)),
            State::Loading => (Vec::new(), None),
        };
        let hits: Vec<Login> = ranked(&logins, &self.window.borrow(), &self.search.text()).into_iter().cloned().collect();
        self.building.set(true);
        self.list.remove_all();
        self.menus.borrow_mut().clear();
        for login in &hits {
            self.list.append(&self.row(login));
        }
        // Keep the login the user selected, else the best match.
        let selected = self.selected.borrow().clone();
        let index = selected.and_then(|(share, id)| hits.iter().position(|l| l.share == share && l.id == id)).unwrap_or(0);
        self.list.select_row(self.list.row_at_index(i32::try_from(index).unwrap_or(0)).as_ref());
        self.shown.replace(hits.clone());
        self.building.set(false);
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
    }

    /// A row: the login's name, and a menu to copy one of its fields.
    fn row(self: &Rc<Self>, login: &Login) -> adw::ActionRow {
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&login.title))
            .activatable(true)
            .build();
        row.add_prefix(&gtk::Image::from_icon_name("dialog-password-symbolic"));
        let items = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        let popover = gtk::Popover::builder().child(&items).build();
        let menu = gtk::MenuButton::builder()
            .icon_name("edit-copy-symbolic")
            .tooltip_text("Copy a Field (Shift+Enter)")
            .valign(gtk::Align::Center)
            .css_classes(["flat", "circular"])
            .popover(&popover)
            .build();
        menu.update_property(&[gtk::accessible::Property::Label("Copy a Field")]);
        // The fields are read each time the menu opens, and dropped when it closes.
        // Each opening gets a number: a read that ends after its menu closed
        // (or opened again) drops its fields.
        let opening = Rc::new(Cell::new(0u32));
        let (login, weak, open) = (login.clone(), Rc::downgrade(self), opening.clone());
        popover.connect_show(move |popover| {
            open.set(open.get().wrapping_add(1));
            clear(&items);
            items.append(&adw::Spinner::builder().height_request(24).margin_top(8).margin_bottom(8).build());
            let (items, popover, login, weak) = (items.clone(), popover.downgrade(), login.clone(), weak.clone());
            let (open, this) = (open.clone(), open.get());
            glib::spawn_future_local(async move {
                let read = fields(&login).await;
                if open.get() != this {
                    return;
                }
                clear(&items);
                let fields = match read {
                    Ok(f) if f.is_empty() => return items.append(&note("No fields to copy")),
                    Ok(f) => f,
                    Err(e) => return items.append(&note(&describe(&e).1)),
                };
                for (name, value) in fields {
                    let button = gtk::Button::builder().label(format!("Copy {name}")).css_classes(["flat"]).build();
                    // Regular weight and left-aligned, like a GNOME menu.
                    if let Some(label) = button.child().and_downcast::<gtk::Label>() {
                        label.set_xalign(0.0);
                        label.add_css_class("body");
                    }
                    let (popover, weak) = (popover.clone(), weak.clone());
                    button.connect_clicked(move |b| {
                        copy_secret(b, value.clone());
                        popover.upgrade().inspect(gtk::Popover::popdown);
                        if weak.upgrade().is_some_and(|p| p.is_shown()) {
                            toggle_page();
                        }
                    });
                    items.append(&button);
                }
                if let Some(first) = items.first_child() {
                    first.grab_focus();
                }
            });
        });
        popover.connect_closed(move |p| {
            opening.set(opening.get().wrapping_add(1));
            p.child().and_downcast::<gtk::Box>().iter().for_each(clear);
        });
        row.add_suffix(&menu);
        self.menus.borrow_mut().push(menu);
        row
    }

    /// The page is open. While the island closes it, it stays mapped a bit
    /// longer, for the animation: only the island's stack knows.
    fn is_shown(&self) -> bool {
        let Some(root) = self.root.upgrade() else { return false };
        let stack = root.ancestor(gtk::Stack::static_type()).and_downcast::<gtk::Stack>();
        let page = stack.and_then(|s| s.visible_child());
        root.is_mapped() && page.is_none_or(|c| c == root || root.is_ancestor(&c))
    }

    /// Types the login of row `index`: the username, Tab, then the password.
    /// Nothing is typed if the page closes (Escape) or opens again before it
    /// types, if the user went to another screen while it read the secrets,
    /// or if another window has the focus when it would type.
    fn pick(self: &Rc<Self>, index: i32) {
        if self.busy.get() {
            return;
        }
        let Some(login) = usize::try_from(index).ok().and_then(|i| self.shown.borrow().get(i).cloned()) else { return };
        // The window to type in, kept now: opening the page again changes `self.window`.
        let target = self.window.borrow().id;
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
                    let root = p.root.upgrade();
                    let island = root.as_ref().and_then(|r| r.root()).and_downcast::<gtk::Window>();
                    // The user went to another screen meanwhile: the page action
                    // works on the focused screen, so it would open the page there.
                    // Type nothing, and leave this page open.
                    if !island.as_ref().is_some_and(|w| w.is_active()) {
                        return;
                    }
                    // The page closes, and niri gives the keyboard back to the window.
                    toggle_page();
                    // Keys typed while the island closes get lost: wait until the
                    // page is gone and the island has lost the keyboard, then for
                    // niri to settle the window's focus. Under 1 s, the password
                    // got lost after the Tab in 2 of 3 headless runs.
                    // shortcut: polls, then a fixed 1 s; wait on a focus event if the shell gets one.
                    for _ in 0..40 {
                        if !root.as_ref().is_some_and(|r| r.is_mapped()) && !island.as_ref().is_some_and(|w| w.is_active()) {
                            break;
                        }
                        glib::timeout_future(Duration::from_millis(50)).await;
                    }
                    glib::timeout_future(Duration::from_millis(1000)).await;
                    // A shell page took the keyboard meanwhile (this one again, or
                    // the launcher): the keys would go to its search.
                    if p.is_shown() || p.opened.get() != opened || shell_has_keyboard() {
                        return;
                    }
                    // The user went to another window meanwhile, or another
                    // program's layer (a launcher) has the keyboard: the keys
                    // could land in a chat, a terminal or a search.
                    if target.is_none() || focused_now().await != target {
                        return;
                    }
                    let text = if !username.is_empty() { format!("{username}	{password}") } else { password };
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

fn clear(items: &gtk::Box) {
    while let Some(c) = items.first_child() {
        items.remove(&c);
    }
}

/// A line of text in a copy menu.
fn note(text: &str) -> gtk::Label {
    gtk::Label::builder().label(text).css_classes(["dim-label"]).wrap(true).max_width_chars(30).margin_top(8).margin_bottom(8).margin_start(8).margin_end(8).build()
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
        let (page, root) = Page::new();
        // The widget owns the page. The page holds the widget only weakly, so both go when the shell drops it.
        root.connect_destroy(move |_| {
            let _ = &page;
        });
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
    fn finds_the_window_focused_last() {
        let windows = serde_json::json!([
            { "id": 1, "app_id": "old", "title": "", "focus_timestamp": { "secs": 10, "nanos": 5 } },
            { "id": 2, "app_id": "org.mozilla.firefox", "title": "GitHub", "focus_timestamp": { "secs": 10, "nanos": 9 } },
            { "id": 3, "app_id": "never", "title": "", "focus_timestamp": null },
        ]);
        let w = last_focused(&windows);
        assert_eq!((w.id, w.app_id.as_str()), (Some(2), "org.mozilla.firefox"));
        assert_eq!(last_focused(&serde_json::json!([])).id, None);
    }

    #[test]
    fn finds_the_window_focused_now() {
        // A layer surface has the keyboard: no window is focused, even the one focused last.
        let windows = serde_json::json!([
            { "id": 1, "is_focused": false, "focus_timestamp": { "secs": 10, "nanos": 9 } },
            { "id": 2, "is_focused": false, "focus_timestamp": { "secs": 10, "nanos": 5 } },
        ]);
        assert_eq!(current_focus(&windows), None);
        let windows = serde_json::json!([{ "id": 1, "is_focused": false }, { "id": 2, "is_focused": true }]);
        assert_eq!(current_focus(&windows), Some(2));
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
