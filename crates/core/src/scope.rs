//! Lifetimes for what modules and screens create. Each module runs in its own
//! scope, and each set of screen windows in another. Subscriptions, tasks and
//! cleanups made while a scope runs belong to it: when it drops, the
//! subscriptions are removed, the tasks stop, and the cleanups run. So a module
//! can stop without restarting the shell.

use gtk::glib;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::{Rc, Weak};
use std::task::{Context, Poll};

/// Something a subscription can be removed from (an `Observable`).
pub(crate) trait Unsubscribe {
    fn unsubscribe(&self, id: u64);
}

#[derive(Default)]
pub struct Scope {
    subscriptions: RefCell<Vec<(Weak<dyn Unsubscribe>, u64)>>,
    tasks: RefCell<HashMap<u64, glib::JoinHandle<()>>>,
    next_task: Cell<u64>,
    // shortcut: cleanups are only run at drop, never pruned. Fine for the few
    // per module (a D-Bus name, a watched command); prune if a module adds many.
    cleanups: RefCell<Vec<Box<dyn FnOnce()>>>,
}

thread_local! {
    static CURRENT: RefCell<Vec<Rc<Scope>>> = const { RefCell::new(Vec::new()) };
}

impl Scope {
    pub fn new() -> Rc<Self> {
        Rc::default()
    }

    /// Runs `f` inside this scope: what it creates belongs to the scope.
    pub fn run<R>(self: &Rc<Self>, f: impl FnOnce() -> R) -> R {
        CURRENT.with(|c| c.borrow_mut().push(self.clone()));
        let r = f();
        CURRENT.with(|c| c.borrow_mut().pop());
        r
    }

    /// The scope running now, if any.
    pub fn current() -> Option<Rc<Self>> {
        CURRENT.with(|c| c.borrow().last().cloned())
    }

    pub(crate) fn track(&self, from: Weak<dyn Unsubscribe>, id: u64) {
        self.subscriptions.borrow_mut().push((from, id));
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        for (from, id) in self.subscriptions.take() {
            if let Some(from) = from.upgrade() {
                from.unsubscribe(id);
            }
        }
        self.tasks.take().into_values().for_each(|t| t.abort());
        // Last made, first undone.
        self.cleanups.take().into_iter().rev().for_each(|f| f());
    }
}

/// Runs `f` when the current scope ends. Outside a scope, never.
pub fn on_drop(f: impl FnOnce() + 'static) {
    if let Some(s) = Scope::current() {
        s.cleanups.borrow_mut().push(Box::new(f));
    }
}

/// Like `glib::spawn_future_local`, but the future runs inside the current
/// scope (what it creates belongs to it), and stops when the scope ends.
pub fn spawn(fut: impl Future<Output = ()> + 'static) {
    let Some(scope) = Scope::current() else {
        glib::spawn_future_local(fut);
        return;
    };
    let id = scope.next_task.get();
    scope.next_task.set(id + 1);
    let (weak, done) = (Rc::downgrade(&scope), Rc::downgrade(&scope));
    let fut = InScope { scope: weak, fut: Box::pin(fut) };
    let handle = glib::spawn_future_local(async move {
        fut.await;
        if let Some(s) = done.upgrade() {
            s.tasks.borrow_mut().remove(&id);
        }
    });
    // It cannot have finished yet: spawned futures first run on the next main loop turn.
    scope.tasks.borrow_mut().insert(id, handle);
}

struct InScope<F> {
    scope: Weak<Scope>,
    fut: Pin<Box<F>>,
}

impl<F: Future<Output = ()>> Future for InScope<F> {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        match self.scope.upgrade() {
            Some(s) => s.run(|| self.fut.as_mut().poll(cx)),
            None => Poll::Ready(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Observable;

    #[test]
    fn dropping_a_scope_removes_its_subscriptions_and_runs_cleanups() {
        let o = Observable::new(0);
        let calls = Rc::new(Cell::new(0));
        let cleaned = Rc::new(Cell::new(false));
        let scope = Scope::new();
        let (c, d) = (calls.clone(), cleaned.clone());
        scope.run(|| {
            o.subscribe(move |_| c.set(c.get() + 1));
            on_drop(move || d.set(true));
        });
        o.set(1);
        assert_eq!(calls.get(), 2); // initial + set
        drop(scope);
        assert!(cleaned.get());
        o.set(2);
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn subscriptions_made_in_a_callback_join_its_scope() {
        let (outer, inner) = (Observable::new(0), Observable::new(0));
        let calls = Rc::new(Cell::new(0));
        let scope = Scope::new();
        let (i, c) = (inner.clone(), calls.clone());
        scope.run(|| {
            outer.subscribe(move |v| {
                if *v == 1 {
                    let c = c.clone();
                    i.subscribe(move |_| c.set(c.get() + 1));
                }
            })
        });
        outer.set(1); // subscribes to `inner`, inside the scope
        drop(scope);
        inner.set(5);
        assert_eq!(calls.get(), 1); // only the initial call
    }
}
