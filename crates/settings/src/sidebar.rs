//! GNOME Settings' layout: one sidebar with every page, a search entry on top,
//! and headings for the modules and the plugins. The chosen page shows on the
//! right; a narrow window shows one side at a time.

use adw::prelude::*;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq)]
pub enum Section {
    Main,
    Modules,
    Plugins,
}

pub struct Panel {
    /// "page:<name>" or "module:<id>".
    pub id: String,
    pub title: String,
    pub icon: String,
    pub section: Section,
    pub page: gtk::Widget,
    /// Shown at the end of the sidebar row ("Off").
    pub suffix: Option<gtk::Widget>,
}

impl Panel {
    pub fn main(name: &str, title: &str, icon: &str, page: &impl IsA<gtk::Widget>) -> Self {
        Panel { id: format!("page:{name}"), title: title.into(), icon: icon.into(), section: Section::Main, page: page.clone().upcast(), suffix: None }
    }
}

thread_local! {
    static LIST: gtk::glib::WeakRef<gtk::ListBox> = gtk::glib::WeakRef::new();
    static SEARCH: gtk::glib::WeakRef<gtk::SearchEntry> = gtk::glib::WeakRef::new();
}

/// Shows the page `id` ("page:keyboard", "module:monitor"). False when there is none.
pub fn select(id: &str) -> bool {
    let Some(list) = LIST.with(|l| l.upgrade()) else { return false };
    // A search could hide the row.
    if let Some(s) = SEARCH.with(|s| s.upgrade()) {
        s.set_text("");
    }
    let mut i = 0;
    while let Some(row) = list.row_at_index(i) {
        if row.widget_name() == id {
            list.select_row(Some(&row));
            // In a narrow window, select alone does not move to the page.
            row.emit_activate();
            return true;
        }
        i += 1;
    }
    false
}

pub fn build(panels: Vec<Panel>, in_window: bool) -> adw::NavigationSplitView {
    let list = gtk::ListBox::builder().css_classes(["navigation-sidebar"]).build();
    let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();
    let mut info: HashMap<String, (Section, String, String)> = HashMap::new();
    for p in &panels {
        let item = gtk::Box::builder().spacing(12).build();
        item.append(&gtk::Image::from_icon_name(&p.icon));
        item.append(&gtk::Label::builder().label(&p.title).xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build());
        if let Some(s) = &p.suffix {
            item.append(s);
        }
        list.append(&gtk::ListBoxRow::builder().child(&item).name(&p.id).build());
        stack.add_named(&p.page, Some(&p.id));
        info.insert(p.id.clone(), (p.section, p.title.clone(), keywords(&p.title, &p.page)));
    }
    let info = Rc::new(info);

    // Headings before the first module and the first plugin still shown.
    let i = info.clone();
    list.set_header_func(move |row, before| {
        let section = |r: &gtk::ListBoxRow| i.get(r.widget_name().as_str()).map(|x| x.0);
        let mine = section(row);
        let heading = match mine {
            Some(Section::Modules) => "Modules",
            Some(Section::Plugins) => "Plugins",
            _ => "",
        };
        let new = before.map(section) != Some(mine);
        let label = (new && !heading.is_empty()).then(|| {
            gtk::Label::builder().label(heading).xalign(0.0).css_classes(["heading", "dim-label"]).margin_start(12).margin_top(18).margin_bottom(6).build()
        });
        row.set_header(label.as_ref());
    });

    // Search: every word must appear in the page's title or in its rows.
    let search = gtk::SearchEntry::builder().placeholder_text("Search settings").margin_start(12).margin_end(12).margin_bottom(6).build();
    let (i, s) = (info.clone(), search.clone());
    list.set_filter_func(move |row| {
        let query = s.text().to_lowercase();
        let words = i.get(row.widget_name().as_str()).map(|x| x.2.as_str()).unwrap_or("");
        query.split_whitespace().all(|w| words.contains(w))
    });
    let l = list.clone();
    search.connect_search_changed(move |_| {
        l.invalidate_filter();
        l.invalidate_headers();
    });

    let content_page = adw::NavigationPage::builder().title("Settings").build();
    let content_header = adw::HeaderBar::builder().show_start_title_buttons(in_window).show_end_title_buttons(in_window).build();
    let content_view = adw::ToolbarView::new();
    content_view.add_top_bar(&content_header);
    content_view.set_content(Some(&stack));
    content_page.set_child(Some(&content_view));

    let split = adw::NavigationSplitView::builder().min_sidebar_width(230.0).max_sidebar_width(280.0).content(&content_page).build();
    let (st, cp, sp, i) = (stack.clone(), content_page.clone(), split.clone(), info.clone());
    list.connect_row_selected(move |_, row| {
        let Some(row) = row else { return };
        let id = row.widget_name();
        st.set_visible_child_name(&id);
        cp.set_title(i.get(id.as_str()).map(|x| x.1.as_str()).unwrap_or(""));
    });
    list.connect_row_activated(move |_, _| sp.set_show_content(true));
    list.select_row(list.row_at_index(0).as_ref());
    LIST.with(|l| l.set(Some(&list)));
    SEARCH.with(|s| s.set(Some(&search)));

    let side = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    side.append(&search);
    side.append(&gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build());
    let side_header = adw::HeaderBar::builder().show_start_title_buttons(in_window).show_end_title_buttons(false).build();
    let side_view = adw::ToolbarView::new();
    side_view.add_top_bar(&side_header);
    side_view.set_content(Some(&side));
    split.set_sidebar(Some(&adw::NavigationPage::builder().title("Shell Settings").child(&side_view).build()));
    // Typing anywhere in the sidebar searches.
    search.set_key_capture_widget(Some(&side_view));
    split
}

/// The page's title, its groups' and rows' titles and subtitles, lowercase.
fn keywords(title: &str, page: &gtk::Widget) -> String {
    let mut words = vec![title.to_lowercase()];
    let mut stack = vec![page.clone()];
    while let Some(w) = stack.pop() {
        if let Some(g) = w.downcast_ref::<adw::PreferencesGroup>() {
            words.push(g.title().to_lowercase());
        }
        if let Some(r) = w.downcast_ref::<adw::PreferencesRow>() {
            words.push(r.title().to_lowercase());
        }
        if let Some(r) = w.downcast_ref::<adw::ActionRow>() {
            words.push(r.subtitle().unwrap_or_default().to_lowercase());
        }
        if let Some(r) = w.downcast_ref::<adw::ExpanderRow>() {
            words.push(r.subtitle().to_lowercase());
        }
        let mut c = w.first_child();
        while let Some(child) = c {
            c = child.next_sibling();
            stack.push(child);
        }
    }
    words.join(" ")
}
