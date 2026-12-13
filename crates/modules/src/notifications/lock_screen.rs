//! What the lock screen shows of the notifications. The shell sends it to
//! `nirikara-lock` on its stdin, one line per change, already filtered by the
//! user's choice: the lock never gets text it must not show.

use super::Notification;
use gtk::glib;
use gtk::prelude::*;

/// One notification on the lock screen: icon (a `gio::Icon` string), app,
/// title and body. The title and body are empty unless the level is "full".
pub type Item = (String, String, String, String);

/// The line for `list` at `level` ("off", "count", "apps" or "full").
pub fn line(list: &[Notification], level: &str) -> String {
    let count = if level == "off" { 0 } else { list.len() as u32 };
    let items: Vec<Item> = match level {
        "apps" | "full" => list
            .iter()
            .map(|n| {
                let full = level == "full";
                // The image only in full: it can be a contact's photo.
                let icon = n.app_icon.as_ref().or(n.image.as_ref().filter(|_| full));
                let icon = icon.and_then(IconExt::to_string).map(String::from).unwrap_or_default();
                let text = |s: &str| if full { s.to_string() } else { String::new() };
                (icon, n.app_name.clone(), text(&n.summary), text(&plain(&n.body)))
            })
            .collect(),
        _ => Vec::new(),
    };
    // Variant text escapes newlines: one message per line.
    (count, items).to_variant().print(false).to_string()
}

/// Reads a line from [`line`].
pub fn parse(line: &str) -> Option<(u32, Vec<Item>)> {
    glib::Variant::parse(Some(&<(u32, Vec<Item>)>::static_variant_type()), line.trim()).ok()?.get()
}

/// The body without its markup (`<b>`, `<a href>`…).
fn plain(body: &str) -> String {
    gtk::pango::parse_markup(body, '\0').map(|(_, text, _)| text.to_string()).unwrap_or_else(|_| body.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(app: &str, summary: &str, body: &str) -> Notification {
        Notification {
            id: 1,
            app_name: app.into(),
            app_icon: Some(gtk::gio::ThemedIcon::new("mail-unread-symbolic").upcast()),
            image: None,
            summary: summary.into(),
            body: body.into(),
            actions: Vec::new(),
            critical: false,
            timeout: None,
            time: glib::DateTime::now_local().unwrap(),
        }
    }

    #[test]
    fn levels_send_only_what_may_show() {
        let list = [note("Mail", "Dana", "Lunch at <b>noon</b>?\nOr later")];
        assert_eq!(parse(&line(&list, "off")), Some((0, vec![])));
        assert_eq!(parse(&line(&list, "count")), Some((1, vec![])));
        let (_, apps) = parse(&line(&list, "apps")).unwrap();
        assert_eq!((apps[0].1.as_str(), apps[0].2.as_str(), apps[0].3.as_str()), ("Mail", "", ""));
        let full = line(&list, "full");
        assert!(!full.contains('\n'), "one message per line");
        let (_, items) = parse(&full).unwrap();
        assert_eq!(items[0].0, "mail-unread-symbolic");
        assert_eq!((items[0].2.as_str(), items[0].3.as_str()), ("Dana", "Lunch at noon?\nOr later"));
    }
}
