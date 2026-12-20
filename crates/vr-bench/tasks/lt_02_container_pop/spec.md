Define `pub trait Container { type Item; fn pop(&mut self) -> Option<Self::Item>; }`, `pub struct List<T> { pub items: Vec<T> }`, and `impl<T> Container for List<T>`.
