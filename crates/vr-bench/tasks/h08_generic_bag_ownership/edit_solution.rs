#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bag<T> {
    pub items: Vec<T>,
}

impl<T> Bag<T> {
    pub fn new() -> Self {
        return Bag { items: Vec::new() };
    }

    pub fn push(&mut self, item: T) {
        self.items.push(item);
    }

    pub fn len(&self) -> usize {
        return self.items.len();
    }

    pub fn into_vec(self) -> Vec<T> {
        return self.items;
    }

    pub fn count_where(&self, predicate: impl Fn(&T) -> bool) -> usize {
        let mut count: usize = 0;
        for item in self.items.iter() {
            if predicate(item) {
                count += 1;
            }
        }
        return count;
    }

    pub fn map_into<U>(self, mapper: impl Fn(T) -> U) -> Vec<U> {
        let mut out: Vec<U> = Vec::with_capacity(self.items.len());
        for item in self.items.into_iter() {
            out.push(mapper(item));
        }
        return out;
    }

    pub fn map_filter_into<U>(self, mapper: impl Fn(T) -> Option<U>) -> Vec<U> {
        let mut out: Vec<U> = Vec::new();
        for item in self.items.into_iter() {
            match mapper(item) {
                Some(u) => out.push(u),
                None => {}
            }
        }
        return out;
    }

    pub fn last(&self) -> Option<&T> {
        return self.items.last();
    }
}
