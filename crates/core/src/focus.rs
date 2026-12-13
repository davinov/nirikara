//! Keyboard access to the shell, like GNOME's Ctrl+Alt+Tab. Each press of the
//! "focus-shell" action gives the keyboard to the next bar of the focused screen
//! (the island, then the wings), and after the last one back to the windows.
//! Escape gives it back too, and so does a change of window or workspace: an
//! activated item (a dock app, a workspace dot) moves the focus away.

use gtk::prelude::*;
use gtk4_layer_shell::{KeyboardMode, LayerShell};
use std::cell::{Cell, RefCell};

#[derive(Default)]
pub struct Focus {
    /// The bar that has the keyboard, by its place in [`Shell::focus_stops`].
    at: Cell<Option<usize>>,
    held: RefCell<Option<gtk::Window>>,
    /// niri's focused window and workspace when the bar took the keyboard.
    seen: Cell<(Option<u64>, Option<u64>)>,
}

impl Focus {
    /// Gives the keyboard to the next of `stops`, or back to the windows after the
    /// last. `set_island` sets the mode of an island's window (true when it was one):
    /// the island manages it itself.
    pub fn next(&self, stops: &[gtk::Window], set_island: &dyn Fn(&gtk::Window, bool) -> bool, seen: (Option<u64>, Option<u64>)) {
        let next = self.at.get().map_or(0, |i| i + 1);
        let Some(w) = stops.get(next) else { return self.release(set_island) };
        // The new bar first: between the two, niri would focus a window for a moment.
        if !set_island(w, true) {
            w.set_keyboard_mode(KeyboardMode::Exclusive);
        }
        if self.held.borrow().as_ref().is_some_and(|old| old != w) {
            self.release(set_island);
        }
        w.set_focus_visible(true);
        // Always from the first item: the old focus may sit on a page that closed
        // since (the launcher's search entry).
        GtkWindowExt::set_focus(w, None::<&gtk::Widget>);
        w.child_focus(gtk::DirectionType::TabForward);
        self.at.set(Some(next));
        self.held.replace(Some(w.clone()));
        self.seen.set(seen);
    }

    /// Gives the keyboard back to the windows.
    pub fn release(&self, set_island: &dyn Fn(&gtk::Window, bool) -> bool) {
        self.at.set(None);
        if let Some(w) = self.held.take()
            && !set_island(&w, false)
        {
            w.set_keyboard_mode(KeyboardMode::None);
        }
    }

    /// niri's focus moved: give the keyboard back. While a bar has the keyboard,
    /// niri reports no focused window; any window focused after that, or another
    /// workspace, means an item moved the focus.
    pub fn moved(&self, (window, ws): (Option<u64>, Option<u64>)) -> bool {
        if self.held.borrow().is_none() {
            return false;
        }
        let (seen_window, seen_ws) = self.seen.get();
        if window.is_none() {
            self.seen.set((None, seen_ws));
            return ws != seen_ws;
        }
        ws != seen_ws || window != seen_window
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_focused_after_the_grab_gives_the_keyboard_back() {
        if gtk::init().is_err() {
            return; // no display
        }
        let f = Focus::default();
        assert!(!f.moved((Some(2), Some(1))), "nothing held");
        f.held.replace(Some(gtk::Window::new()));
        f.seen.set((Some(2), Some(1)));
        assert!(!f.moved((Some(2), Some(1))));
        assert!(!f.moved((None, Some(1))), "the bar has the keyboard");
        assert!(f.moved((Some(2), Some(1))), "the same window, focused again");
        f.seen.set((Some(2), Some(1)));
        assert!(f.moved((None, Some(3))), "another workspace");
    }
}
