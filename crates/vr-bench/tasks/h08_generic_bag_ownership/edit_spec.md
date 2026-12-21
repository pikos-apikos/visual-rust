Add two methods to `impl<T> Bag<T>` while preserving all existing methods:

- `pub fn map_filter_into<U>(self, mapper: impl Fn(T) -> Option<U>) -> Vec<U>`: consume `self`, apply `mapper` to each element in order, and collect all `Some(u)` values.
- `pub fn last(&self) -> Option<&T>`: return a shared reference to the last item in `self.items`, or `None` if empty.
