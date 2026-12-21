Implement a generic owned collection `Bag<T>` with borrowing and consuming higher-order methods:

1. Define `(derive Debug/Clone/PartialEq/Eq) pub struct Bag<T> { pub items: Vec<T> }`.
2. Implement `impl<T> Bag<T>` with:
   - `pub fn new() -> Self`
   - `pub fn push(&mut self, item: T)`
   - `pub fn len(&self) -> usize`
   - `pub fn into_vec(self) -> Vec<T>`
   - `pub fn count_where(&self, predicate: impl Fn(&T) -> bool) -> usize`
   - `pub fn map_into<U>(self, mapper: impl Fn(T) -> U) -> Vec<U>`
