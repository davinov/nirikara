//! GNOME Settings' layout: one sidebar with every page, a search button in
//! its header, and headings for the modules' and the plugins' pages. The chosen page
//! shows on the right; a narrow window shows one side at a time.

use adw::prelude::*;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq)]
pub enum Section {
    Main,
    /// The modules' own pages.
    Modules,
    /// The plugins' own pages, after the modules'.
    Plugins,
}

impl Section {
    fn title(self) -> Option<&'static str> {
        match self {
            Section::Main => None,
            Section::Modules => Some("Modules"),
            Section::Plugins => Some("Plugins"),
        }
    }
}

pub struct Panel {
    /// "page:<name>" or "module:<id>".
    pub id: String,
    pub title: String,
    pub icon: String,
    pub section: Section,
    pub page: gtk::Widget,
    /// The module's switch: the row shows while it is on.
    pub shown_by: Option<adw::SwitchRow>,
}

impl Panel {
    pub fn main(name: &str, title: &str, icon: &str, page: &impl IsA<gtk::Widget>) -> Self {
        Panel { id: format!("page:{name}"), title: title.into(), icon: icon.into(), section: Section::Main, page: page.clone().upcast(), shown_by: None }
    }
}

thread_local! {
    static SIDEBAR: gtk::glib::WeakRef<adw::Sidebar> = gtk::glib::WeakRef::new();
    static SPLIT: gtk::glib::WeakRef<adw::NavigationSplitView> = gtk::glib::WeakRef::new();
    static SEARCH: gtk::glib::WeakRef<gtk::SearchEntry> = gtk::glib::WeakRef::new();
    /// The panels' ids, in the sidebar's order.
    static IDS: std::cell::RefCell<Vec<String>> = Default::default();
}

/// Shows the page `id` ("page:keyboard", "module:monitor"). False when there is none.
pub fn select(id: &str) -> bool {
    let Some(sidebar) = SIDEBAR.with(|s| s.upgrade()) else { return false };
    // A search could hide the item.
    if let Some(s) = SEARCH.with(|s| s.upgrade()) {
        s.set_text("");
    }
    let Some(i) = IDS.with(|ids| ids.borrow().iter().position(|x| x == id)) else { return false };
    // A module that is off hides its page.
    if sidebar.item(i as u32).is_none_or(|item| !item.is_visible()) {
        return false;
    }
    sidebar.set_selected(i as u32);
    // In a narrow window, selecting alone does not move to the page.
    if let Some(split) = SPLIT.with(|s| s.upgrade()) {
        split.set_show_content(true);
    }
    true
}

pub fn build(panels: Vec<Panel>, in_window: bool) -> adw::NavigationSplitView {
    let sidebar = adw::Sidebar::new();
    let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();
    // Each item, with its panel's id, title and search words.
    let mut items: Vec<(adw::SidebarItem, String, String, String)> = Vec::new();
    // `panels` come sorted by section: a new section starts a new heading.
    let mut current: Option<(Section, adw::SidebarSection)> = None;
    for p in &panels {
        if current.as_ref().map(|c| c.0) != Some(p.section) {
            if let Some((_, s)) = current.take() {
                sidebar.append(s);
            }
            let s = adw::SidebarSection::new();
            s.set_title(p.section.title());
            current = Some((p.section, s));
        }
        let item = adw::SidebarItem::new(&p.title);
        item.set_icon_name(Some(&p.icon));
        if let Some(switch) = &p.shown_by {
            switch.bind_property("active", &item, "visible").sync_create().build();
        }
        current.as_ref().unwrap().1.append(item.clone());
        stack.add_named(&p.page, Some(&p.id));
        items.push((item, p.id.clone(), p.title.clone(), keywords(&p.title, &p.page)));
    }
    if let Some((_, s)) = current {
        sidebar.append(s);
    }
    IDS.with(|ids| *ids.borrow_mut() = items.iter().map(|i| i.1.clone()).collect());
    let items = Rc::new(items);

    // Search: every word must appear in the page's title or in its rows.
    let search = gtk::SearchEntry::builder().placeholder_text("Search settings").hexpand(true).build();
    let (i, s) = (items.clone(), search.clone());
    let filter = gtk::CustomFilter::new(move |obj| {
        let query = s.text().to_lowercase();
        let words = i.iter().find(|x| x.0.upcast_ref::<gtk::glib::Object>() == obj).map(|x| x.3.as_str()).unwrap_or("");
        query.split_whitespace().all(|w| words.contains(w))
    });
    sidebar.set_filter(Some(&filter));
    sidebar.set_placeholder(Some(
        &adw::StatusPage::builder().icon_name("edit-find-symbolic").title("No Results Found").css_classes(["compact"]).build(),
    ));
    search.connect_search_changed(move |_| filter.changed(gtk::FilterChange::Different));
    let search_bar = gtk::SearchBar::builder().child(&search).build();
    search_bar.connect_entry(&search);

    let content_page = adw::NavigationPage::builder().title("Settings").build();
    let content_header = adw::HeaderBar::builder().show_start_title_buttons(in_window).show_end_title_buttons(in_window).build();
    let content_view = adw::ToolbarView::new();
    content_view.add_top_bar(&content_header);
    content_view.set_content(Some(&stack));
    content_page.set_child(Some(&content_view));

    let split = adw::NavigationSplitView::builder().min_sidebar_width(260.0).max_sidebar_width(300.0).content(&content_page).build();
    let (st, cp, i) = (stack.clone(), content_page.clone(), items.clone());
    sidebar.connect_selected_notify(move |sb| {
        let Some((_, id, title, _)) = i.get(sb.selected() as usize) else { return };
        st.set_visible_child_name(id);
        cp.set_title(title);
    });
    let sp = split.clone();
    sidebar.connect_activated(move |_, _| sp.set_show_content(true));
    sidebar.set_selected(0);
    if let Some((_, id, title, _)) = items.first() {
        stack.set_visible_child_name(id);
        content_page.set_title(title);
    }
    SIDEBAR.with(|s| s.set(Some(&sidebar)));
    SPLIT.with(|s| s.set(Some(&split)));
    SEARCH.with(|s| s.set(Some(&search)));

    // Adwaita Demo's layout: a search button in the header opens the search bar.
    let toggle = gtk::ToggleButton::builder().icon_name("system-search-symbolic").tooltip_text("Search").build();
    nirikara_core::widgets::name(&toggle, "Search");
    toggle.bind_property("active", &search_bar, "search-mode-enabled").bidirectional().sync_create().build();
    let side_header = adw::HeaderBar::builder().show_start_title_buttons(in_window).show_end_title_buttons(false).build();
    side_header.pack_start(&toggle);
    let side_view = adw::ToolbarView::new();
    side_view.add_top_bar(&side_header);
    side_view.add_top_bar(&search_bar);
    side_view.set_content(Some(&sidebar));
    split.set_sidebar(Some(&adw::NavigationPage::builder().title("Shell Settings").child(&side_view).build()));
    // Typing anywhere in the sidebar opens the search.
    search_bar.set_key_capture_widget(Some(&side_view));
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
