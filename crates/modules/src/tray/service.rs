//! System tray (StatusNotifierItem) through the `system-tray` crate.
//! That crate needs tokio, so it runs in its own thread with its own runtime.

use niri_shell_core::Observable;
use std::rc::Rc;
use system_tray::client::{ActivateRequest, Client, Event};

pub use system_tray::item::{IconPixmap, StatusNotifierItem};
pub use system_tray::menu::{MenuItem, MenuType, ToggleState, ToggleType, TrayMenu};

#[derive(Clone, Debug)]
pub struct TrayItem {
    /// D-Bus address of the item: its key for requests.
    pub address: String,
    pub item: StatusNotifierItem,
    pub menu: Option<TrayMenu>,
}

enum Request {
    Activate(ActivateRequest),
    AboutToShow { address: String, menu_path: String },
}

pub struct Tray {
    pub items: Rc<Observable<Vec<TrayItem>>>,
    requests: async_channel::Sender<Request>,
}

impl Tray {
    pub fn new() -> Rc<Self> {
        let (items_tx, items_rx) = async_channel::unbounded::<Vec<TrayItem>>();
        let (req_tx, req_rx) = async_channel::unbounded::<Request>();
        if niri_shell_core::is_fake() {
            return Rc::new(Self { items: Observable::new(Vec::new()), requests: req_tx });
        }
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
            rt.block_on(async move {
                let client = match Client::new().await {
                    Ok(c) => c,
                    Err(e) => return eprintln!("tray: {e}"),
                };
                let mut events = client.subscribe();
                let map = client.items();
                let snapshot = || {
                    let mut v: Vec<TrayItem> = map
                        .lock()
                        .unwrap()
                        .iter()
                        .map(|(addr, (item, menu))| TrayItem { address: addr.clone(), item: item.clone(), menu: menu.clone() })
                        .collect();
                    v.sort_by(|a, b| a.item.id.cmp(&b.item.id));
                    v
                };
                let _ = items_tx.send(snapshot()).await;
                loop {
                    tokio::select! {
                        ev = events.recv() => match ev {
                            Ok(Event::Add(..) | Event::Update(..) | Event::Remove(..)) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                                if items_tx.send(snapshot()).await.is_err() { break }
                            }
                            Err(_) => break,
                        },
                        req = req_rx.recv() => match req {
                            Ok(Request::Activate(r)) => { if let Err(e) = client.activate(r).await { eprintln!("tray: {e}") } }
                            Ok(Request::AboutToShow { address, menu_path }) => { let _ = client.about_to_show_menuitem(address, menu_path, 0).await; }
                            Err(_) => break,
                        },
                    }
                }
            });
        });
        let items = Observable::new(Vec::new());
        let i = items.clone();
        niri_shell_core::spawn(async move {
            while let Ok(v) = items_rx.recv().await {
                i.set(v);
            }
        });
        // When the module stops: the thread's loop ends, and its D-Bus connection with it,
        // so the next start can be the tray watcher again.
        let r = req_tx.clone();
        niri_shell_core::on_drop(move || {
            r.close();
        });
        Rc::new(Self { items, requests: req_tx })
    }

    /// Left click on the icon.
    pub fn activate(&self, address: &str) {
        let _ =
            self.requests.try_send(Request::Activate(ActivateRequest::Default { address: address.into(), x: 0, y: 0 }));
    }

    /// Lets the app fill its menu before we show it.
    pub fn about_to_show(&self, item: &TrayItem) {
        if let Some(menu_path) = &item.item.menu {
            let _ = self
                .requests
                .try_send(Request::AboutToShow { address: item.address.clone(), menu_path: menu_path.clone() });
        }
    }

    pub fn activate_menu_item(&self, item: &TrayItem, id: i32) {
        let Some(menu_path) = item.item.menu.clone() else { return };
        let _ = self.requests.try_send(Request::Activate(ActivateRequest::MenuItem {
            address: item.address.clone(),
            menu_path,
            submenu_id: id,
        }));
    }
}
