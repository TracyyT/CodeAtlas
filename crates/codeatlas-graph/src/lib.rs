//! Cross-file symbol resolution and dependency graphs.
//!
//! Edges always point from the dependent to its dependency: `a -> b` means
//! that `a` uses `b`. Impact analysis therefore walks edges backwards.

mod algorithms;
mod export;
mod graph;
mod link;
mod manifest;
mod modules;
mod tables;
mod views;

pub use algorithms::{Cycle, Direction, Visit};
pub use export::{to_dot, to_mermaid};
pub use graph::{CodeGraph, Edge, EdgeKind, Location, Node, NodeId, NodeKind, file_id, symbol_id};
pub use link::{LinkedFile, Links, Unresolved, UnresolvedKind, UnresolvedReason};
pub use views::{Grouping, architecture_graph, call_graph, file_graph, symbol_graph};
