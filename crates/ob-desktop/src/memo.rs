//! Views computed from the open budget, kept until the budget changes.
//!
//! egui draws every frame from scratch, so a screen that builds its rows from the budget would
//! rebuild them on every mouse movement. A memo keeps each result for the budget revision it was
//! computed from (see `Session::revision`) and computes it again only after an edit, a reload or
//! a sync replaces the budget.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::hash::Hash;
use std::rc::Rc;

/// The most results of one kind kept for one revision, such as reports for different filters.
const MAX_PER_KIND: usize = 32;

#[derive(Default)]
pub struct Memo {
    revision: u64,
    kinds: HashMap<TypeId, Box<dyn Any>>,
}

impl Memo {
    /// The value for `key` computed from budget `revision`, computing it with `make` if this memo
    /// does not have it yet. Keys of different types, or for values of different types, never
    /// meet.
    pub fn get<K, T>(&mut self, revision: u64, key: K, make: impl FnOnce() -> T) -> Rc<T>
    where
        K: Eq + Hash + 'static,
        T: 'static,
    {
        if self.revision != revision {
            self.kinds.clear();
            self.revision = revision;
        }
        let values = self
            .kinds
            .entry(TypeId::of::<(K, T)>())
            .or_insert_with(|| Box::new(HashMap::<K, Rc<T>>::new()))
            .downcast_mut::<HashMap<K, Rc<T>>>()
            .expect("one map for each key and value type");
        if let Some(value) = values.get(&key) {
            return Rc::clone(value);
        }
        if values.len() >= MAX_PER_KIND {
            values.clear();
        }
        let value = Rc::new(make());
        values.insert(key, Rc::clone(&value));
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_values_until_the_revision_changes() {
        let mut memo = Memo::default();
        let runs = std::cell::Cell::new(0);
        let mut get = |revision, key: &str| {
            let value = memo.get(revision, key.to_owned(), || {
                runs.set(runs.get() + 1);
                format!("{key}@{revision}")
            });
            String::clone(&value)
        };
        assert_eq!(get(1, "a"), "a@1");
        assert_eq!(get(1, "a"), "a@1");
        assert_eq!(get(1, "b"), "b@1");
        assert_eq!(get(2, "a"), "a@2");
        assert_eq!(runs.get(), 3);
    }

    #[test]
    fn value_types_are_kept_apart() {
        let mut memo = Memo::default();
        let n = memo.get(1, (), || 7u32);
        let s = memo.get(1, (), || "seven");
        assert_eq!((*n, *s), (7, "seven"));
    }
}
