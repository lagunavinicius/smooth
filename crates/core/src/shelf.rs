//! Room for a certain number of things that can be had again, such as small pictures.
use std::collections::HashMap;

/// What was not asked for the longest makes room for what is new.
pub struct Shelf<T> {
    room: usize,
    asked: u64,
    all: HashMap<String, (u64, T)>,
}
impl<T> Shelf<T> {
    pub fn new(room: usize) -> Shelf<T> {
        Shelf { room, asked: 0, all: HashMap::new() }
    }
    pub fn get(&mut self, key: &str) -> Option<&T> {
        self.asked += 1;
        let x = self.all.get_mut(key)?;
        x.0 = self.asked;
        Some(&x.1)
    }
    pub fn put(&mut self, key: String, what: T) {
        self.asked += 1;
        self.all.insert(key, (self.asked, what));
        if self.all.len() > self.room {
            if let Some(k) = self.all.iter().min_by_key(|x| x.1 .0).map(|x| x.0.clone()) {
                self.all.remove(&k);
            }
        }
    }
    /// Without counting as asking for it.
    pub fn has(&self, key: &str) -> bool {
        self.all.contains_key(key)
    }
    pub fn clear(&mut self) {
        self.all = HashMap::new();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_looked_at_stays_and_the_rest_makes_room() {
        let mut s = Shelf::new(2);
        s.put("a".into(), 1);
        s.put("b".into(), 2);
        assert_eq!(s.get("a"), Some(&1));
        s.put("c".into(), 3);
        assert_eq!((s.has("a"), s.has("b"), s.has("c")), (true, false, true));
        // The same one again needs no room.
        s.put("c".into(), 4);
        assert_eq!([s.get("a").copied(), s.get("c").copied()], [Some(1), Some(4)]);
        s.clear();
        assert_eq!(s.get("a"), None);
    }
}
