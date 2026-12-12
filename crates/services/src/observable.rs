use std::cell::RefCell;
use std::rc::Rc;

type Subscriber<T> = Rc<dyn Fn(&T)>;

/// A value that calls its subscribers when it changes.
pub struct Observable<T> {
    value: RefCell<T>,
    subs: RefCell<Vec<Subscriber<T>>>,
}

impl<T: Clone + 'static> Observable<T> {
    pub fn new(value: T) -> Rc<Self> {
        Rc::new(Self { value: RefCell::new(value), subs: RefCell::new(Vec::new()) })
    }

    pub fn get(&self) -> T {
        self.value.borrow().clone()
    }

    /// Stores the value and calls every subscriber.
    pub fn set(&self, value: T) {
        *self.value.borrow_mut() = value.clone();
        // Clone the list so a subscriber may subscribe or read without a borrow panic.
        let subs = self.subs.borrow().clone();
        for f in subs {
            f(&value);
        }
    }

    /// Calls `f` now with the current value, then on every change.
    // shortcut: subscriptions are never removed, so widgets of an unplugged
    // monitor stay in memory. Fine for a few hotplugs; add handles if that grows.
    pub fn subscribe(&self, f: impl Fn(&T) + 'static) {
        f(&self.get());
        self.subs.borrow_mut().push(Rc::new(f));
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
    use std::cell::Cell;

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
