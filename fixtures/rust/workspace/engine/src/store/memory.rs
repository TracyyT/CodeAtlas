use std::collections::HashMap;

#[derive(Default)]
pub struct Memory {
    entries: HashMap<String, String>,
}

impl Memory {
    pub fn insert(&mut self, key: &str, value: String) {
        self.entries.insert(key.to_owned(), value);
    }
}
