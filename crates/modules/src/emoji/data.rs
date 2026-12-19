//! GTK's own emoji data: the emoji with their names and keywords in the user's
//! language, and the recent emoji that GTK apps share (Ctrl+. in a text field).
//! The data is not public API, but its format has not changed in GTK 4:
//! `a(aussasasu)`, that is codepoints, English name, name, English keywords,
//! keywords and group.

use gtk::glib::translate::{FromGlibPtrContainer, ToGlibPtr};
use gtk::{gio, glib, prelude::*};

const RECENT_SCHEMA: &str = "org.gtk.gtk4.Settings.EmojiChooser";
const RECENT_KEY: &str = "recently-used-emoji";
/// Like GTK's chooser: three rows of seven.
const MAX_RECENT: usize = 21;

pub struct Emoji {
    /// GTK's entry for it, kept to write the recent list.
    item: glib::Variant,
    /// A skin tone, or 0.
    modifier: u32,
    pub text: String,
    pub name: String,
    pub group: u32,
    /// The folded words of its names and keywords, for the search.
    words: Vec<String>,
}

impl Emoji {
    fn new(item: glib::Variant, modifier: u32) -> Self {
        let codes: Vec<u32> = item.child_value(0).get().unwrap_or_default();
        // As GTK does: 0 and the first skin tone are placeholders.
        let text = codes
            .iter()
            .map(|&c| match c {
                0 if modifier == 0 => 0xfe0f,
                0 | 0x1f3fb => modifier,
                c => c,
            })
            .filter(|&c| c != 0)
            .filter_map(char::from_u32)
            .collect();
        let string = |i| item.child_value(i).str().unwrap_or_default().to_string();
        let list = |i| item.child_value(i).get::<Vec<String>>().unwrap_or_default();
        let (name_en, name) = (string(1), string(2));
        let words = [name_en, name.clone()].into_iter().chain(list(3)).chain(list(4)).flat_map(|s| fold(&s)).collect();
        let group = item.child_value(5).get().unwrap_or_default();
        Self { item, modifier, text, name, group, words }
    }

    /// True if each term starts one of its words.
    pub fn matches(&self, terms: &[String]) -> bool {
        terms.iter().all(|t| self.words.iter().any(|w| w.starts_with(t.as_str())))
    }
}

/// Lowercase words, and their ASCII forms ("étoile" also gives "etoile").
pub fn fold(text: &str) -> Vec<String> {
    let mut ascii = std::ptr::null_mut();
    // SAFETY: GLib returns two new string arrays, and we take both.
    unsafe {
        let words = glib::ffi::g_str_tokenize_and_fold(text.to_glib_none().0, c"en".as_ptr(), &mut ascii);
        let mut words: Vec<String> = FromGlibPtrContainer::from_glib_full(words);
        let ascii: Vec<String> = FromGlibPtrContainer::from_glib_full(ascii);
        words.extend(ascii);
        words
    }
}

/// All the emoji, in GTK's order.
pub fn load() -> Vec<Emoji> {
    let lang = gtk::pango::Language::default().to_str().to_string();
    let short = lang.split('-').next().unwrap_or_default().to_string();
    let Some(bytes) = [lang.as_str(), &short, "en"].into_iter().find_map(by_language) else {
        eprintln!("emoji: GTK's emoji data is missing");
        return Vec::new();
    };
    let all = glib::Variant::from_bytes_with_type(&bytes, glib::VariantTy::new("a(aussasasu)").unwrap());
    all.iter().map(|item| Emoji::new(item, 0)).collect()
}

/// English is built into GTK. The other languages are files next to it.
fn by_language(lang: &str) -> Option<glib::Bytes> {
    let path = format!("/org/gtk/libgtk/emoji/{lang}.data");
    let lookup = || gio::resources_lookup_data(&path, gio::ResourceLookupFlags::NONE).ok();
    lookup().or_else(|| {
        let resource = gio::Resource::load(format!("/usr/share/gtk-4.0/emoji/{lang}.gresource")).ok()?;
        gio::resources_register(&resource);
        lookup()
    })
}

/// GTK's recent emoji setting. None if the schema is not installed.
pub fn settings() -> Option<gio::Settings> {
    gio::SettingsSchemaSource::default()?.lookup(RECENT_SCHEMA, true)?;
    Some(gio::Settings::new(RECENT_SCHEMA))
}

pub fn recent(settings: &gio::Settings) -> Vec<Emoji> {
    let pairs = settings.value(RECENT_KEY);
    pairs.iter().map(|p| Emoji::new(p.child_value(0), p.child_value(1).get().unwrap_or_default())).collect()
}

/// Puts `emoji` first in the recent list.
pub fn remember(settings: &gio::Settings, emoji: &Emoji) {
    let pair = |item: glib::Variant, modifier: u32| glib::Variant::tuple_from_iter([item, modifier.to_variant()]);
    let same = |p: &glib::Variant| p.child_value(0) == emoji.item && p.child_value(1).get() == Some(emoji.modifier);
    let old = settings.value(RECENT_KEY);
    let pairs = std::iter::once(pair(emoji.item.clone(), emoji.modifier)).chain(old.iter().filter(|p| !same(p)).take(MAX_RECENT - 1));
    let list = glib::Variant::array_from_iter_with_type(glib::VariantTy::new("((aussasasu)u)").unwrap(), pairs);
    if let Err(e) = settings.set_value(RECENT_KEY, &list) {
        eprintln!("emoji: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search() {
        let item = glib::Variant::tuple_from_iter([
            vec![0x2b50u32].to_variant(),
            "star".to_variant(),
            "étoile".to_variant(),
            vec!["night".to_string()].to_variant(),
            vec!["nuit".to_string()].to_variant(),
            1u32.to_variant(),
        ]);
        let star = Emoji::new(item, 0);
        assert_eq!(star.text, "⭐");
        let terms = |s: &str| fold(s);
        assert!(star.matches(&terms("sta")));
        assert!(star.matches(&terms("etoi")));
        assert!(star.matches(&terms("Étoile nui")));
        assert!(!star.matches(&terms("moon")));
    }

    #[test]
    fn skin_tone() {
        // Waving hand, with the tone placeholder.
        let item = glib::Variant::tuple_from_iter([
            vec![0x1f44bu32, 0].to_variant(),
            "waving hand".to_variant(),
            "".to_variant(),
            Vec::<String>::new().to_variant(),
            Vec::<String>::new().to_variant(),
            0u32.to_variant(),
        ]);
        assert_eq!(Emoji::new(item.clone(), 0).text, "👋\u{fe0f}");
        assert_eq!(Emoji::new(item, 0x1f3fd).text, "👋🏽");
    }
}

#[cfg(test)]
mod real {
    use gtk::glib;

    /// GTK's French data, from its file: English needs GTK started.
    #[test]
    fn french() {
        let bytes = super::by_language("fr").expect("gtk4 ships the French emoji data");
        let all = glib::Variant::from_bytes_with_type(&bytes, glib::VariantTy::new("a(aussasasu)").unwrap());
        let all: Vec<_> = all.iter().map(|i| super::Emoji::new(i, 0)).collect();
        assert!(all.len() > 1000);
        let star = all.iter().find(|e| e.text == "⭐").unwrap();
        assert!(star.matches(&super::fold("etoile")));
        assert!(star.matches(&super::fold("star")));
    }
}
