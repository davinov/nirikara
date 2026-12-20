//! A nirikara plugin: the running containers, from Docker and Podman. Podman
//! serves the Docker API too, so one small HTTP client covers both. It talks
//! to each socket that exists: rootless Podman (`$XDG_RUNTIME_DIR/podman/podman.sock`,
//! from `podman.socket`) and Docker (`/var/run/docker.sock`).
//! A wing item, next to the tray, shows the number of running containers. It hides when no socket
//! answers, or when nothing runs. A click opens a page with one row per container:
//! its image, state and ports, and buttons to stop it, restart it, or follow its
//! logs in the default terminal (xdg-terminal-exec).
//! Built as `libcontainers.so`; install it next to `containers.plugin` (see the plugin docs in website/).
//! In the gallery it talks to no socket: a knob sets fake containers.

use adw::prelude::*;
use gtk::glib::{self, subclass::prelude::*};
use gtk::gio;
use nirikara_plugin::{Extension, Point, implement, is_gallery, launch};
use serde::Deserialize;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::{Path, PathBuf};

/// The timer's step, in seconds. The list is read at each step while the page
/// is open, and every `SLOW` steps while it is closed.
const STEP: u32 = 2;
const SLOW: u32 = 15;
/// The app action that opens and closes the island page.
const PAGE: &str = "plugin.containers";

/// Where a container runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Engine {
    Podman,
    Docker,
}

impl Engine {
    const ALL: [Engine; 2] = [Engine::Podman, Engine::Docker];

    fn name(self) -> &'static str {
        match self {
            Engine::Podman => "Podman",
            Engine::Docker => "Docker",
        }
    }

    /// The command line tool that talks to the same socket.
    fn cli(self) -> &'static str {
        match self {
            Engine::Podman => "podman",
            Engine::Docker => "docker",
        }
    }

    fn socket(self) -> PathBuf {
        match self {
            Engine::Podman => glib::user_runtime_dir().join("podman/podman.sock"),
            Engine::Docker => "/var/run/docker.sock".into(),
        }
    }
}

/// A container, as `GET /containers/json` lists it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Container {
    pub id: String,
    /// Docker puts a `/` in front of each name.
    pub names: Option<Vec<String>>,
    pub image: String,
    /// `running`, `paused`, `restarting`…
    pub state: String,
    /// Said for people: "Up 2 hours".
    pub status: String,
    pub ports: Option<Vec<Port>>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Port {
    pub private_port: u16,
    /// On the host. Missing (or 0) when the port is not published.
    pub public_port: Option<u16>,
    #[serde(rename = "Type")]
    pub kind: String,
}

impl Container {
    fn name(&self) -> String {
        let first = self.names.iter().flatten().next();
        first.map_or_else(|| self.id.chars().take(12).collect(), |n| n.trim_start_matches('/').to_string())
    }

    /// The image, without the default registry: "nginx:latest", not
    /// "docker.io/library/nginx:latest".
    fn image(&self) -> &str {
        let image = self.image.strip_prefix("docker.io/").unwrap_or(&self.image);
        image.strip_prefix("library/").unwrap_or(image)
    }

    /// "8080→80/tcp, 5432/tcp". Docker lists a published port once per IP
    /// family: each one shows once.
    fn ports(&self) -> String {
        let mut seen = Vec::new();
        for p in self.ports.iter().flatten() {
            let kind = if p.kind.is_empty() { "tcp" } else { &p.kind };
            let text = match p.public_port.filter(|&n| n != 0) {
                Some(public) => format!("{public}→{}/{kind}", p.private_port),
                None => format!("{}/{kind}", p.private_port),
            };
            if !seen.contains(&text) {
                seen.push(text);
            }
        }
        seen.join(", ")
    }

    /// "Up 2 hours · 8080→80/tcp"
    fn details(&self) -> String {
        let state = if self.status.is_empty() { &self.state } else { &self.status };
        [state.to_string(), self.ports()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
    }
}

/// "1 running container", "3 running containers".
fn running(n: usize) -> String {
    match n {
        0 => "No running containers".into(),
        1 => "1 running container".into(),
        n => format!("{n} running containers"),
    }
}

/// An id that can go in a request line: the daemon gives hex ids.
fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Splits an HTTP response into its status code and body.
fn parse(raw: &[u8]) -> Result<(u16, &[u8]), String> {
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("no end of headers")?;
    let head = std::str::from_utf8(&raw[..end]).map_err(|e| e.to_string())?;
    let code = head.lines().next().and_then(|l| l.split_whitespace().nth(1)).and_then(|c| c.parse().ok());
    Ok((code.ok_or("no status code")?, &raw[end + 4..]))
}

/// One HTTP/1.0 request on a unix socket. HTTP/1.0, so the daemon closes the
/// connection at the end and sends no chunks.
async fn request(socket: &Path, method: &str, target: &str) -> Result<(u16, Vec<u8>), String> {
    let client = gio::SocketClient::new();
    // Stopping a container waits up to 10 seconds for it.
    client.set_timeout(30);
    let address = gio::UnixSocketAddress::new(socket);
    let conn = client.connect_future(&address).await.map_err(|e| e.to_string())?;
    let req = format!("{method} {target} HTTP/1.0\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n");
    conn.output_stream().write_all_future(req.into_bytes(), glib::Priority::DEFAULT).await.map_err(|(_, e)| e.to_string())?;
    let input = conn.input_stream();
    let mut raw = Vec::new();
    loop {
        let bytes = input.read_bytes_future(64 * 1024, glib::Priority::DEFAULT).await.map_err(|e| e.to_string())?;
        if bytes.is_empty() {
            break;
        }
        raw.extend_from_slice(&bytes);
    }
    let (code, body) = parse(&raw)?;
    Ok((code, body.to_vec()))
}

/// The running containers behind one socket.
async fn list(socket: &Path) -> Result<Vec<Container>, String> {
    let (code, body) = request(socket, "GET", "/containers/json").await?;
    if code != 200 {
        return Err(format!("HTTP {code}: {}", String::from_utf8_lossy(&body).trim()));
    }
    serde_json::from_slice(&body).map_err(|e| e.to_string())
}

/// The gallery's containers, from both engines: published ports, a port that
/// is not published, no ports, and a paused one. Redis is restarting, so its
/// row waits.
fn fake() -> Vec<(Engine, Container)> {
    let port = |private, public: Option<u16>| Port { private_port: private, public_port: public, kind: "tcp".into() };
    let c = |id: &str, name: &str, image: &str, state: &str, status: &str, ports| Container {
        id: id.into(),
        names: Some(vec![format!("/{name}")]),
        image: image.into(),
        state: state.into(),
        status: status.into(),
        ports: Some(ports),
    };
    vec![
        (Engine::Podman, c("a1", "web", "docker.io/library/nginx:latest", "running", "Up 2 hours", vec![port(80, Some(8080)), port(80, Some(8080))])),
        (Engine::Podman, c("b2", "redis", "docker.io/library/redis:7", "restarting", "Restarting (1) 4 seconds ago", vec![port(6379, None)])),
        (Engine::Docker, c("c3", "db", "postgres:16", "running", "Up 3 days", vec![port(5432, None)])),
        (Engine::Docker, c("d4", "worker", "ghcr.io/acme/worker:1.4", "paused", "Up 5 minutes (Paused)", vec![])),
    ]
}

/// Opens or closes the island page.
fn toggle_page() {
    if let Some(shell) = gio::Application::default() {
        shell.activate_action(PAGE, None);
    }
}

thread_local! {
    /// The live wing object: the page and the gallery's knob read it.
    static WING: glib::WeakRef<ContainersWing> = glib::WeakRef::new();
}

mod imp {
    use super::*;

    #[derive(Default, glib::Properties)]
    #[properties(wrapper_type = super::ContainersWing)]
    pub struct ContainersWing {
        /// Running containers, from every socket.
        #[property(get, set)]
        pub count: Cell<u32>,
        /// What the tooltip says. Notified when the list changes: the page redraws.
        #[property(get, set)]
        pub summary: RefCell<String>,
        /// The wing item shows: a socket answered, and a container runs.
        #[property(get, set)]
        pub shown: Cell<bool>,
        pub containers: RefCell<Vec<(Engine, Container)>>,
        /// The containers being stopped or restarted, by id: their rows wait.
        pub pending: RefCell<HashSet<String>>,
        /// A read runs: the next step skips.
        pub busy: Cell<bool>,
        /// Open pages: one per screen at most.
        pub open: Cell<u32>,
        pub ticks: Cell<u32>,
        /// The last error of each socket, so it is logged once, not every step.
        pub errors: RefCell<[String; 2]>,
        pub timer: RefCell<Option<glib::SourceId>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ContainersWing {
        const NAME: &'static str = "NirikaraContainersWing";
        type Type = super::ContainersWing;
    }

    #[glib::derived_properties]
    impl ObjectImpl for ContainersWing {
        /// The plugin turned on: read now, then on each step. A socket that
        /// comes or goes later is seen at the next read.
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            WING.with(|i| i.set(Some(&*obj)));
            if is_gallery() {
                self.pending.borrow_mut().insert("b2".into());
                obj.show(true, fake());
                return;
            }
            obj.refresh();
            let weak = obj.downgrade();
            let id = glib::timeout_add_seconds_local(STEP, move || {
                let Some(o) = weak.upgrade() else { return glib::ControlFlow::Break };
                let ticks = o.imp().ticks.get().wrapping_add(1);
                o.imp().ticks.set(ticks);
                if o.imp().open.get() > 0 || ticks % SLOW == 0 {
                    o.refresh();
                }
                glib::ControlFlow::Continue
            });
            self.timer.replace(Some(id));
        }

        /// The plugin turned off.
        fn dispose(&self) {
            if let Some(id) = self.timer.take() {
                id.remove();
            }
        }
    }
}

glib::wrapper! {
    pub struct ContainersWing(ObjectSubclass<imp::ContainersWing>);
}

impl ContainersWing {
    /// `found`: a socket answered. The page redraws only when the list changed.
    fn show(&self, found: bool, containers: Vec<(Engine, Container)>) {
        let n = containers.len();
        self.set_shown(found && n > 0);
        self.set_count(n as u32);
        if *self.imp().containers.borrow() == containers && !self.imp().summary.borrow().is_empty() {
            return;
        }
        self.imp().containers.replace(containers);
        self.imp().summary.replace(running(n));
        self.notify_summary();
    }

    /// Reads the list from every socket that exists.
    fn refresh(&self) {
        if is_gallery() || self.imp().busy.replace(true) {
            return;
        }
        let weak = self.downgrade();
        glib::spawn_future_local(async move {
            let mut found = false;
            let mut all: Vec<(Engine, Container)> = Vec::new();
            for (i, engine) in Engine::ALL.into_iter().enumerate() {
                let socket = engine.socket();
                // No socket: the engine is not installed, or not started.
                let result = if socket.exists() { Some(list(&socket).await) } else { None };
                let error = match result {
                    Some(Ok(containers)) => {
                        found = true;
                        // A socket can point to the other one: show each container once.
                        for c in containers {
                            if !all.iter().any(|(_, o)| o.id == c.id) {
                                all.push((engine, c));
                            }
                        }
                        String::new()
                    }
                    Some(Err(e)) => e,
                    None => String::new(),
                };
                let Some(o) = weak.upgrade() else { return };
                let mut errors = o.imp().errors.borrow_mut();
                if !error.is_empty() && errors[i] != error {
                    eprintln!("nirikara containers: {}: {error}", socket.display());
                }
                errors[i] = error;
            }
            if let Some(o) = weak.upgrade() {
                o.imp().busy.set(false);
                o.show(found, all);
            }
        });
    }

    /// Stops or restarts a container (`what` is "stop" or "restart"), then reads the list again.
    fn act(&self, engine: Engine, id: &str, what: &'static str) {
        if is_gallery() {
            return eprintln!("containers: {what} {id} (gallery: nothing runs)");
        }
        if !safe_id(id) || !self.imp().pending.borrow_mut().insert(id.to_string()) {
            return;
        }
        self.notify_summary();
        let (weak, id) = (self.downgrade(), id.to_string());
        glib::spawn_future_local(async move {
            match request(&engine.socket(), "POST", &format!("/containers/{id}/{what}")).await {
                // 304: it was already stopped.
                Ok((204 | 304, _)) => {}
                Ok((code, body)) => eprintln!("nirikara containers: cannot {what} {id}: HTTP {code}: {}", String::from_utf8_lossy(&body).trim()),
                Err(e) => eprintln!("nirikara containers: cannot {what} {id}: {e}"),
            }
            if let Some(o) = weak.upgrade() {
                o.imp().pending.borrow_mut().remove(&id);
                o.notify_summary();
                o.refresh();
            }
        });
    }
}

/// Follows a container's logs in the default terminal, with the tool of its engine.
fn logs(engine: Engine, id: &str) {
    toggle_page();
    if is_gallery() {
        return eprintln!("containers: logs {id} (gallery: nothing runs)");
    }
    if safe_id(id) {
        launch::command(&["xdg-terminal-exec", engine.cli(), "logs", "-f", id]);
    }
}

impl Extension for ContainersWing {
    fn create(&self) -> gtk::Widget {
        // GNOME's "container" icon, from the Icon Library dev kit (CC0). It is not
        // installed with Adwaita: the plugin ships it next to its `.plugin` file.
        let icon = gtk::Image::from_icon_name("container-symbolic");
        let label = gtk::Label::builder().css_classes(["numeric"]).build();
        let content = gtk::Box::builder().spacing(4).build();
        content.append(&icon);
        content.append(&label);
        let button = gtk::Button::builder().child(&content).css_classes(["flat"]).build();
        button.update_property(&[gtk::accessible::Property::Label("Containers")]);
        button.connect_clicked(|_| toggle_page());
        self.bind_property("count", &label, "label").sync_create().build();
        self.bind_property("shown", &button, "visible").sync_create().build();
        self.bind_property("summary", &button, "tooltip-text").sync_create().build();
        button.upcast()
    }
}

mod knobs_imp {
    use super::*;

    #[derive(Default)]
    pub struct ContainersKnobs;

    #[glib::object_subclass]
    impl ObjectSubclass for ContainersKnobs {
        const NAME: &'static str = "NirikaraContainersKnobs";
        type Type = super::ContainersKnobs;
    }

    impl ObjectImpl for ContainersKnobs {}
}

glib::wrapper! {
    /// Gallery only: turns the fake containers on and off.
    pub struct ContainersKnobs(ObjectSubclass<knobs_imp::ContainersKnobs>);
}

impl Extension for ContainersKnobs {
    fn create(&self) -> gtk::Widget {
        let section = adw::ExpanderRow::builder().title("Containers").subtitle("Plugin").build();
        let running = adw::SwitchRow::builder().title("Running Containers").active(true).build();
        running.connect_active_notify(|r| {
            if let Some(icon) = WING.with(|i| i.upgrade()) {
                icon.show(true, if r.is_active() { fake() } else { vec![] });
            }
        });
        section.add_row(&running);
        section.upcast()
    }
}

mod page_imp {
    use super::*;

    #[derive(Default)]
    pub struct ContainersPage;

    #[glib::object_subclass]
    impl ObjectSubclass for ContainersPage {
        const NAME: &'static str = "NirikaraContainersPage";
        type Type = super::ContainersPage;
    }

    impl ObjectImpl for ContainersPage {}
}

glib::wrapper! {
    /// The island page: one row per container, with its actions.
    pub struct ContainersPage(ObjectSubclass<page_imp::ContainersPage>);
}

/// A flat round button with an icon, for a row.
fn row_button(icon: &str, tooltip: &str) -> gtk::Button {
    let button = gtk::Button::builder().icon_name(icon).tooltip_text(tooltip).valign(gtk::Align::Center).css_classes(["flat"]).build();
    button.update_property(&[gtk::accessible::Property::Label(tooltip)]);
    button
}

/// A container's row on the page. Its buttons and its spinner sit in a stack, so a
/// stop or restart swaps them in place.
struct Row {
    row: adw::ActionRow,
    actions: gtk::Stack,
}

/// Makes the row of one container, with its buttons.
fn new_row(engine: Engine, id: &str) -> Row {
    let row = adw::ActionRow::builder().use_markup(false).build();
    // One line for the image, one for the state: a long one ends with "…".
    row.set_title_lines(1);
    row.set_subtitle_lines(2);
    let stop = row_button("media-playback-stop-symbolic", "Stop");
    let i = id.to_string();
    stop.connect_clicked(move |_| {
        if let Some(icon) = WING.with(|w| w.upgrade()) {
            icon.act(engine, &i, "stop");
        }
    });
    let restart = row_button("view-refresh-symbolic", "Restart");
    let i = id.to_string();
    restart.connect_clicked(move |_| {
        if let Some(icon) = WING.with(|w| w.upgrade()) {
            icon.act(engine, &i, "restart");
        }
    });
    let log = row_button("utilities-terminal-symbolic", "Logs");
    let i = id.to_string();
    log.connect_clicked(move |_| logs(engine, &i));
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    buttons.append(&stop);
    buttons.append(&restart);
    buttons.append(&log);
    let actions = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();
    actions.add_named(&buttons, Some("buttons"));
    actions.add_named(&adw::Spinner::builder().valign(gtk::Align::Center).halign(gtk::Align::Center).build(), Some("wait"));
    row.add_suffix(&actions);
    Row { row, actions }
}

/// Updates the page from the wing's last read. Rows are kept by container id and
/// updated in place, so the focused button keeps its focus at each read.
fn fill_page(icon: &ContainersWing, state: &gtk::Label, list: &gtk::ListBox, rows: &RefCell<HashMap<String, Row>>) {
    let containers = icon.imp().containers.borrow();
    let pending = icon.imp().pending.borrow();
    let mut rows = rows.borrow_mut();
    state.set_label(&running(containers.len()));
    // A container that is gone loses its row.
    rows.retain(|id, r| {
        let keep = containers.iter().any(|(_, c)| &c.id == id);
        if !keep {
            list.remove(&r.row);
        }
        keep
    });
    // The engine shows only when both have containers.
    let both = Engine::ALL.iter().all(|e| containers.iter().any(|(c, _)| c == e));
    for (engine, c) in containers.iter() {
        let r = rows.entry(c.id.clone()).or_insert_with(|| {
            let r = new_row(*engine, &c.id);
            list.append(&r.row);
            r
        });
        let mut subtitle = c.image().to_string();
        if both {
            subtitle = format!("{} · {subtitle}", engine.name());
        }
        let details = c.details();
        if !details.is_empty() {
            subtitle = format!("{subtitle}\n{details}");
        }
        r.row.set_title(&c.name());
        r.row.set_subtitle(&subtitle);
        let wait = pending.contains(&c.id);
        // The focused button goes away: the row takes the focus.
        let had_focus = r.actions.focus_child().is_some();
        r.actions.set_visible_child_name(if wait { "wait" } else { "buttons" });
        if wait && had_focus {
            r.row.grab_focus();
        }
    }
}

impl Extension for ContainersPage {
    fn create(&self) -> gtk::Widget {
        // Laid out like the System Updates page: a title and a state, then the list.
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .css_classes(["island-page", "panel"])
            .width_request(380)
            .build();
        let titles = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        titles.append(&gtk::Label::builder().label("Containers").css_classes(["title-4"]).xalign(0.0).build());
        let state = gtk::Label::builder().css_classes(["caption", "dim-label"]).xalign(0.0).build();
        titles.append(&state);
        root.append(&titles);

        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        let empty = gtk::Label::builder().label("No running containers").css_classes(["dim-label"]).margin_top(12).margin_bottom(12).build();
        list.set_placeholder(Some(&empty));
        // A long list scrolls, so the page stays on screen.
        let scroll = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(480)
            .build();
        root.append(&scroll);

        // The wing object holds the list: the shell creates every object before any widget.
        if let Some(icon) = WING.with(|i| i.upgrade()) {
            let rows = Rc::new(RefCell::new(HashMap::new()));
            fill_page(&icon, &state, &list, &rows);
            let (s, l) = (state.downgrade(), list.downgrade());
            let handler = icon.connect_summary_notify(move |icon| {
                if let (Some(s), Some(l)) = (s.upgrade(), l.upgrade()) {
                    fill_page(icon, &s, &l, &rows);
                }
            });
            // The page is gone: stop updating it, and let its rows go.
            let weak = icon.downgrade();
            let handler = RefCell::new(Some(handler));
            root.connect_destroy(move |_| {
                if let (Some(icon), Some(h)) = (weak.upgrade(), handler.take()) {
                    icon.disconnect(h);
                }
            });
            // While the page is open, the list is read at each step.
            let weak = icon.downgrade();
            root.connect_map(move |_| {
                if let Some(icon) = weak.upgrade() {
                    icon.imp().open.set(icon.imp().open.get() + 1);
                    icon.refresh();
                }
            });
            let weak = icon.downgrade();
            root.connect_unmap(move |_| {
                if let Some(icon) = weak.upgrade() {
                    icon.imp().open.set(icon.imp().open.get().saturating_sub(1));
                }
            });
        }
        root.upcast()
    }
}

/// libpeas calls it when it loads the plugin.
///
/// # Safety
/// Called by libpeas only, with its PeasObjectModule.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn peas_register_types(module: *mut c_void) {
    unsafe {
        implement::<ContainersWing>(module, Point::RightWingItem);
        implement::<ContainersPage>(module, Point::IslandPage);
        implement::<ContainersKnobs>(module, Point::GalleryKnobs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_docker_list() {
        let json = br#"[{"Id":"abc123","Names":["/web"],"Image":"nginx","State":"running","Status":"Up 2 hours",
            "Ports":[{"IP":"0.0.0.0","PrivatePort":80,"PublicPort":8080,"Type":"tcp"},
                     {"IP":"::","PrivatePort":80,"PublicPort":8080,"Type":"tcp"},
                     {"PrivatePort":443,"Type":"tcp"}]},
            {"Id":"def456","Names":null,"Image":"alpine","State":"paused","Status":"","Ports":null}]"#;
        let list: Vec<Container> = serde_json::from_slice(json).unwrap();
        assert_eq!(list[0].name(), "web");
        assert_eq!(list[0].details(), "Up 2 hours · 8080→80/tcp, 443/tcp");
        assert_eq!(list[1].name(), "def456");
        let image = |i: &str| Container { image: i.into(), ..Default::default() };
        assert_eq!(image("docker.io/library/nginx:latest").image(), "nginx:latest");
        assert_eq!(image("docker.io/grafana/grafana").image(), "grafana/grafana");
        assert_eq!(image("ghcr.io/acme/worker:1.4").image(), "ghcr.io/acme/worker:1.4");
        assert_eq!(list[1].details(), "paused");
    }

    #[test]
    fn parses_a_response() {
        let raw = b"HTTP/1.0 200 OK\r\nContent-Type: application/json\r\n\r\n[]";
        assert_eq!(parse(raw).unwrap(), (200, &b"[]"[..]));
        assert!(parse(b"HTTP/1.0 200 OK\r\n").is_err());
    }

    #[test]
    fn only_plain_ids_go_in_a_request() {
        assert!(safe_id("4f2a9c"));
        assert!(!safe_id("a b"));
        assert!(!safe_id("../x"));
        assert!(!safe_id(""));
    }

    #[test]
    fn counts_running_containers() {
        assert_eq!(running(0), "No running containers");
        assert_eq!(running(1), "1 running container");
        assert_eq!(running(3), "3 running containers");
    }
}
