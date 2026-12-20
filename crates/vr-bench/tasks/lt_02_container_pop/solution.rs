pub trait Container {
    type Item;
    fn pop(&mut self) -> Option<Self::Item>;
}

pub struct List<T> {
    pub items: Vec<T>,
}

impl<T> Container for List<T> {
    type Item = T;

    fn pop(&mut self) -> Option<Self::Item> {
        match self.items.pop() {
            Some(value) => {
                return Some(value);
            }
            None => {
                return None;
            }
        }
    }
}
