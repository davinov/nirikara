//! Media players over MPRIS (`org.mpris.MediaPlayer2.*` on the session bus).

use gtk::gio;
use gtk::glib::{self, Variant, VariantDict};
use gtk::prelude::*;
use nirikara_core::{Observable, dbus};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const IFACE: &str = "org.mpris.MediaPlayer2.Player";

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Player {
    /// Bus name, like "org.mpris.MediaPlayer2.spotify".
    pub bus: String,
    /// App name, like "Spotify".
    pub identity: String,
    pub title: String,
    pub artist: String,
    /// Cover: a file:// or https:// URL. Empty if none.
    pub art: String,
    pub track: String,
    /// In microseconds; 0 if unknown.
    pub length: i64,
    pub playing: bool,
    /// Playing or paused. A stopped player is left out.
    pub loaded: bool,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_seek: bool,
}

pub struct Media {
    /// Players with something loaded (playing or paused), in the order they appeared.
    pub players: Rc<Observable<Vec<Player>>>,
    /// The player the island shows: the one playing, or the last one picked.
    pub current: Rc<Observable<Option<String>>>,
    /// Position of the current player, in microseconds. Read while the page is open.
    pub position: Rc<Observable<i64>>,
    proxies: RefCell<HashMap<String, gio::DBusProxy>>,
    /// Process of each player, to count an app with two names once.
    pids: RefCell<HashMap<String, u32>>,
}

impl Media {
    pub fn new() -> Rc<Self> {
        let this = Rc::new(Self {
            players: Observable::new(Vec::new()),
            current: Observable::new(None),
            position: Observable::new(0),
            proxies: RefCell::new(HashMap::new()),
            pids: RefCell::new(HashMap::new()),
        });
        let weak = Rc::downgrade(&this);
        nirikara_core::spawn(async move {
            let Ok(bus) = dbus::proxy(
                gio::BusType::Session,
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
            )
            .await
            else {
                return;
            };
            let w = weak.clone();
            let keep = bus.clone();
            // A player starts or quits.
            dbus::on_signal(&bus, "NameOwnerChanged", move |args| {
                // The handler holds the proxy: without it, players that start later go unseen.
                let _ = &keep;
                let (name, _, owner) = args.get::<(String, String, String)>().unwrap_or_default();
                if let (true, Some(this)) = (name.starts_with(PREFIX), w.upgrade()) {
                    match owner.is_empty() {
                        true => this.remove(&name),
                        false => this.add(name),
                    }
                }
            });
            let names = bus.call_future("ListNames", None, gio::DBusCallFlags::NONE, -1).await;
            let names = names.ok().and_then(|v| v.get::<(Vec<String>,)>()).map(|v| v.0).unwrap_or_default();
            if let Some(this) = weak.upgrade() {
                names.into_iter().filter(|n| n.starts_with(PREFIX)).for_each(|n| this.add(n));
            }
        });
        this
    }

    fn add(self: &Rc<Self>, bus: String) {
        let weak = Rc::downgrade(self);
        nirikara_core::spawn(async move {
            let Ok(proxy) = dbus::proxy(gio::BusType::Session, &bus, PATH, IFACE).await else { return };
            let root = dbus::proxy(gio::BusType::Session, &bus, PATH, "org.mpris.MediaPlayer2").await.ok();
            let fallback = bus.trim_start_matches(PREFIX).split('.').next().unwrap_or_default().to_string();
            let identity = root.as_ref().and_then(|r| dbus::prop::<String>(r, "Identity")).unwrap_or(fallback);
            // One app can own two names, even on two connections (VLC: "vlc" and
            // "vlc.instance123"): keep the first name of each process.
            let owner = proxy.name_owner().map(|o| o.to_string()).unwrap_or_default();
            let pid = proxy
                .connection()
                .call_future(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    "org.freedesktop.DBus",
                    "GetConnectionUnixProcessID",
                    Some(&(owner,).to_variant()),
                    None,
                    gio::DBusCallFlags::NONE,
                    1000,
                )
                .await
                .ok()
                .and_then(|v| v.get::<(u32,)>())
                .map(|v| v.0);
            let Some(this) = weak.upgrade() else { return };
            if let Some(pid) = pid {
                if this.pids.borrow().values().any(|p| *p == pid) {
                    return;
                }
                this.pids.borrow_mut().insert(bus.clone(), pid);
            }
            let (w, b) = (weak.clone(), bus.clone());
            let id = identity.clone();
            dbus::on_props_changed(&proxy, move |p| {
                let Some(this) = w.upgrade() else { return };
                if p.cached_property("Metadata").is_some() {
                    return this.set(read(&b, &id, p));
                }
                // The first read came too early (see `refill`): read everything again.
                let (w, b, id, p) = (w.clone(), b.clone(), id.clone(), p.clone());
                nirikara_core::spawn(async move {
                    refill(&p).await;
                    if let Some(this) = w.upgrade() {
                        this.set(read(&b, &id, &p));
                    }
                });
            });
            let pos = this.position.clone();
            let w = weak.clone();
            let b = bus.clone();
            dbus::on_signal(&proxy, "Seeked", move |v| {
                if w.upgrade().is_some_and(|t| t.current.get().as_deref() == Some(&b)) {
                    pos.set(v.get::<(i64,)>().map(|v| v.0).unwrap_or(0));
                }
            });
            if proxy.cached_property("Metadata").is_none() {
                refill(&proxy).await;
            }
            let Some(this) = weak.upgrade() else { return };
            this.proxies.borrow_mut().insert(bus.clone(), proxy.clone());
            this.set(read(&bus, &identity, &proxy));
        });
    }

    fn remove(&self, bus: &str) {
        self.proxies.borrow_mut().remove(bus);
        self.pids.borrow_mut().remove(bus);
        let mut players = self.players.get();
        players.retain(|p| p.bus != bus);
        self.set_players(players);
    }

    /// Adds or updates a player. A stopped player is left out.
    pub fn set(&self, player: Player) {
        let mut players = self.players.get();
        let loaded = player.loaded;
        match players.iter().position(|p| p.bus == player.bus) {
            Some(i) if loaded => players[i] = player,
            Some(i) => _ = players.remove(i),
            None if loaded => players.push(player),
            None => {}
        }
        self.set_players(players);
    }

    fn set_players(&self, players: Vec<Player>) {
        let current = self.current.get();
        let keep = current.as_ref().filter(|c| players.iter().any(|p| &p.bus == *c && p.playing));
        // The player that plays wins; else keep the one shown, if it is still there.
        let next = keep
            .cloned()
            .or_else(|| players.iter().find(|p| p.playing).map(|p| p.bus.clone()))
            .or_else(|| current.filter(|c| players.iter().any(|p| &p.bus == c)))
            .or_else(|| players.first().map(|p| p.bus.clone()));
        self.players.update(players);
        self.current.update(next);
    }

    /// The player the island shows.
    pub fn shown(&self) -> Option<Player> {
        let current = self.current.get()?;
        self.players.get().into_iter().find(|p| p.bus == current)
    }

    /// Shows the next (or previous) player.
    pub fn cycle(&self, step: i32) {
        let players = self.players.get();
        let i = players.iter().position(|p| Some(&p.bus) == self.current.get().as_ref()).unwrap_or(0) as i32;
        let n = players.len() as i32;
        if n > 1 {
            self.current.update(Some(players[(i + step).rem_euclid(n) as usize].bus.clone()));
            self.refresh_position();
        }
    }

    pub fn play_pause(&self) {
        self.call("PlayPause", None);
        if nirikara_core::is_fake() {
            self.fake_update(|p| p.playing = !p.playing);
        }
    }

    pub fn next(&self) {
        self.call("Next", None);
    }

    pub fn previous(&self) {
        self.call("Previous", None);
    }

    /// Jumps to `position` (microseconds) in the current track.
    pub fn seek(&self, position: i64) {
        if let Some(p) = self.shown() {
            let track = glib::variant::ObjectPath::try_from(p.track).ok();
            if let Some(track) = track {
                self.call("SetPosition", Some((track, position).to_variant()));
            }
        }
        self.position.set(position);
    }

    fn call(&self, method: &'static str, args: Option<Variant>) {
        let proxy = self.current.get().and_then(|c| self.proxies.borrow().get(&c).cloned());
        if let Some(proxy) = proxy {
            nirikara_core::spawn(async move { dbus::call(&proxy, method, args).await });
        }
    }

    /// Reads the position again. `Position` is not sent on changes, so the page asks.
    pub fn refresh_position(&self) {
        if nirikara_core::is_fake() {
            if self.shown().is_some_and(|p| p.playing) {
                self.position.set(self.position.get() + 1_000_000);
            }
            return;
        }
        let proxy = self.current.get().and_then(|c| self.proxies.borrow().get(&c).cloned());
        let Some(proxy) = proxy else { return };
        let position = self.position.clone();
        nirikara_core::spawn(async move {
            let args = (IFACE, "Position").to_variant();
            let reply =
                proxy.call_future("org.freedesktop.DBus.Properties.Get", Some(&args), gio::DBusCallFlags::NONE, 1000);
            if let Some(v) = reply.await.ok().and_then(|r| r.child_value(0).as_variant()).and_then(|v| v.get::<i64>()) {
                position.set(v);
            }
        });
    }

    /// Gallery: changes the shown player.
    pub fn fake_update(&self, f: impl FnOnce(&mut Player)) {
        let mut players = self.players.get();
        if let Some(p) = players.iter_mut().find(|p| Some(&p.bus) == self.current.get().as_ref()) {
            f(p);
        }
        self.set_players(players);
    }
}

/// Reads all of the player's properties into the proxy's cache. A player such as
/// Firefox takes its bus name before its object answers: the proxy's first read
/// then gets nothing, and later changes carry only what changed, not the title.
async fn refill(proxy: &gio::DBusProxy) {
    let Some(name) = proxy.name_owner() else { return };
    let reply = proxy
        .connection()
        .call_future(Some(&name), PATH, "org.freedesktop.DBus.Properties", "GetAll", Some(&(IFACE,).to_variant()), None, gio::DBusCallFlags::NONE, 2000)
        .await;
    match reply.ok().and_then(|v| v.get::<(HashMap<String, glib::Variant>,)>()) {
        Some((props,)) => props.into_iter().for_each(|(k, v)| proxy.set_cached_property(&k, Some(&v))),
        None => eprintln!("media: cannot read {}", proxy.name().unwrap_or_default()),
    }
}

fn read(bus: &str, identity: &str, proxy: &gio::DBusProxy) -> Player {
    let meta = proxy.cached_property("Metadata").map(|m| VariantDict::new(Some(&m)));
    let text = |key: &str| meta.as_ref().and_then(|m| m.lookup::<String>(key).ok().flatten()).unwrap_or_default();
    let artist = meta.as_ref().and_then(|m| m.lookup::<Vec<String>>("xesam:artist").ok().flatten()).unwrap_or_default();
    // Players differ: the length is an int64, or a uint64.
    let length = meta
        .as_ref()
        .and_then(|m| m.lookup_value("mpris:length", None))
        .and_then(|v| v.get::<i64>().or_else(|| v.get::<u64>().map(|v| v as i64)));
    let track = meta
        .as_ref()
        .and_then(|m| m.lookup_value("mpris:trackid", None))
        .and_then(|v| v.str().map(String::from).or_else(|| v.get::<glib::variant::ObjectPath>().map(|p| p.to_string())))
        .unwrap_or_default();
    let status = dbus::prop::<String>(proxy, "PlaybackStatus").unwrap_or_default();
    Player {
        bus: bus.into(),
        identity: identity.into(),
        title: text("xesam:title"),
        artist: artist.join(", "),
        art: text("mpris:artUrl"),
        track,
        length: length.unwrap_or(0),
        playing: status == "Playing",
        loaded: status == "Playing" || status == "Paused",
        can_next: dbus::prop(proxy, "CanGoNext").unwrap_or(false),
        can_prev: dbus::prop(proxy, "CanGoPrevious").unwrap_or(false),
        can_seek: dbus::prop(proxy, "CanSeek").unwrap_or(false),
    }
}
