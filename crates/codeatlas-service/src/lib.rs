//! The engine as a long-running service for interactive applications.
//!
//! The desktop application calls [`Service`] in process. Editors talk to
//! [`serve`] over standard input and output. Both exchange the types in
//! [`protocol`], from which the TypeScript declarations are generated.

mod hierarchy;
mod inspect;
mod page;
pub mod protocol;
mod server;
mod service;
mod view;

pub use page::render_page;
pub use server::serve;
pub use service::{EventSink, Service, ServiceError};
