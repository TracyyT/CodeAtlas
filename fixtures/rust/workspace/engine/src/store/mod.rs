mod memory;

use crate::codec::{Codec, Plain};
use memory::Memory;

pub struct Store {
    memory: Memory,
    codec: Plain,
}

impl Store {
    pub fn new() -> Self {
        Self {
            memory: Memory::default(),
            codec: Plain,
        }
    }

    pub fn put(&mut self, key: &str, value: &str) -> usize {
        let encoded = self.codec.encode(value);
        self.memory.insert(key, encoded);
        crate::codec::checksum(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts() {
        let mut store = Store::new();
        assert_eq!(store.put("a", "bc"), 2);
    }
}
