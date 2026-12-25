//! A small key-value engine.

mod codec;
pub mod store;

pub use store::Store;

pub fn open() -> Store {
    Store::new()
}
