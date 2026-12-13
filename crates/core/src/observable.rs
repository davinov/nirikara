use crate::scope::{Scope, Unsubscribe};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

/// (id, scope it was made in, callback).
type Subscriber<T> = (u64, Option<Weak<Scope>>, Rc<dyn Fn(&T)>);

/// A value that calls its subscribers when it changes.
pub struct Observable<T> {
    value: RefCell<T>,
    subs: RefCell<Vec<Subscriber<T>>>,
    next_id: Cell<u64>,
    me: Weak<Self>,
}

impl<T: Clone + 'static> Observable<T> {
    pub fn new(value: T) -> Rc<Self> {
        Rc::new_cyclic(|me| Self {
            value: RefCell::new(value),
            subs: RefCell::new(Vec::new()),
            next_id: Cell::new(0),
            me: me.clone(),
        })
    }

    pub fn get(&self) -> T {
        self.value.borrow().clone()
    }

    /// Stores the value and calls every subscriber, inside the scope it was made in.
    pub fn set(&self, value: T) {
        *self.value.borrow_mut() = value.clone();
        // Clone the list so a subscriber may subscribe or read without a borrow panic.
        let subs = self.subs.borrow().clone();
        for (_, scope, f) in subs {
            match scope.map(|s| s.upgrade()) {
                None => f(&value),
                Some(Some(s)) => s.run(|| f(&value)),
                // Its scope ended between the clone and now.
                Some(None) => {}
            }
        }
    }

    /// Calls `f` now with the current value, then on every change. Made inside a
    /// scope, the subscription ends with it.
    pub fn subscribe(&self, f: impl Fn(&T) + 'static) {
        f(&self.get());
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        let scope = Scope::current();
        if let Some(s) = &scope {
            s.track(self.me.clone(), id);
        }
        self.subs.borrow_mut().push((id, scope.as_ref().map(Rc::downgrade), Rc::new(f)));
    }
}

impl<T> Unsubscribe for Observable<T> {
    fn unsubscribe(&self, id: u64) {
        self.subs.borrow_mut().retain(|(i, _, _)| *i != id);
    }
}

impl<T: Clone + PartialEq + 'static> Observable<T> {
    /// Like [`set`](Self::set), but does nothing when the value is the same.
    pub fn update(&self, value: T) {
        if *self.value.borrow() != value {
            self.set(value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_skips_same_value() {
        let o = Observable::new(1);
        let calls = Rc::new(Cell::new(0));
        let c = calls.clone();
        o.subscribe(move |_| c.set(c.get() + 1));
        o.update(1);
        o.update(2);
        o.set(2);
        assert_eq!(calls.get(), 3); // initial + update(2) + set(2)
        assert_eq!(o.get(), 2);
    }
}
