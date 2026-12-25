#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use codeatlas_core::{ImportKind, Language, ReferenceKind, SymbolKind, Visibility};
use support::{Facts, parse};

#[test]
fn python_declarations_and_scopes() {
    let facts = parse(
        Language::Python,
        r#"
"""Module."""
import os.path
import numpy as np
from .models import User, Base as B
from . import helpers
from shared import *

MAX = 3
service = Service()

class Repo(B, metaclass=Meta):
    """Stores users.

    More text."""
    client: Client
    def __init__(self, db: "Database"):
        self.db = db
        self.cache = Cache()
    def find(self, name: str) -> User | None:
        self.cache.get(name)
        return self.load(name)
    @staticmethod
    def load(name): return super().load(name)

class Cache:
    def get(self, k): pass

def run(repo: Repo, *args, flag=False):
    def nested(): return MAX
    repo.find("x")
    helpers.go()
    r = Repo(1)
    r.find(np)
    return [repo for repo in args]

def _hidden(): unknown_from_star()
"#,
    );
    let repo = facts.symbol("Repo");
    assert_eq!(repo.doc.as_deref(), Some("Stores users."));
    assert_eq!(facts.reference("B").kind, ReferenceKind::Extends);
    assert_eq!(facts.symbol("Repo.find").metrics.unwrap().parameters, 1);
    assert_eq!(facts.symbol("Repo.load").metrics.unwrap().parameters, 1);
    assert_eq!(facts.symbol("MAX").kind, SymbolKind::Constant);
    assert_eq!(facts.symbol("_hidden").visibility, Visibility::Private);
    assert_eq!(facts.root("self.cache.get"), "self:Repo");
    assert_eq!(facts.root("super.load"), "super:Repo");
    assert_eq!(facts.root("repo.find"), "typed:symbol:Repo");
    assert_eq!(facts.root("r.find"), "typed:symbol:Repo");
    assert_eq!(facts.root("helpers.go"), "import:.");
    assert_eq!(facts.root("MAX"), "symbol:MAX");
    let specs: Vec<_> = facts
        .imports
        .iter()
        .map(|i| (i.specifier.as_str(), i.local.as_deref()))
        .collect();
    assert!(specs.contains(&("os.path", None)) && specs.contains(&("os", Some("os"))));
    assert!(facts.imports.iter().any(|i| i.kind == ImportKind::Glob));
}

#[test]
fn python_dunder_all_and_conditional_definitions() {
    let facts = parse(
        Language::Python,
        r#"
__all__ = ["_public"]
def _public(): pass
def other(): pass
if x:
    def pick(): pass
else:
    def pick(): pass
pick()
"#,
    );
    assert!(facts.symbol("_public").exported);
    assert!(!facts.symbol("other").exported);
    assert_eq!(facts.root("pick"), "symbol:pick|symbol:pick~2");
}

#[test]
fn python_indentation_changes_fingerprint() {
    let a = parse(
        Language::Python,
        "def f():\n    if a:\n        b()\n        c()\n",
    );
    let b = parse(
        Language::Python,
        "def f():\n    if a:\n        b()\n    c()\n",
    );
    assert_ne!(a.symbol("f").fingerprint, b.symbol("f").fingerprint);
}

#[test]
fn python_metrics() {
    let facts = parse(
        Language::Python,
        r#"
def f(a, *, b=1):
    if a and b: pass
    elif b: pass
    for x in a:
        while x: pass
    try: pass
    except E: pass
    match a:
        case 1: pass
        case _: pass
    return [y for y in a if y]
"#,
    );
    let metrics = facts.symbol("f").metrics.unwrap();
    // 1 + if + and + elif + for + while + except + case 1 + for-in + if clause
    assert_eq!(metrics.cyclomatic, 10);
    assert_eq!(metrics.max_nesting, 2);
    assert_eq!(metrics.parameters, 2);
}

#[test]
fn rust_items_and_paths() {
    let facts = parse(
        Language::Rust,
        r#"
use crate::store::{self, Store as S, codec::*};
use std::fmt;
pub mod child;
mod private;

impl Engine {
    pub fn new(store: S) -> Self { Self { store, n: helper() } }
    fn run(&self) { self.store.save(); self.step(); Self::check(1); println!("{}", helper()); }
    fn step(&self) {}
    fn check(n: u32) {}
}
/// An engine.
/// Runs.
#[derive(Debug)]
pub struct Engine { store: S, n: u32 }
impl fmt::Display for Engine { fn fmt(&self) {} }
impl fmt::Debug for Engine { fn fmt(&self) {} }
pub(crate) trait Job: Send { fn go(&self); }
impl Job for super::Remote { fn go(&self) {} }
fn helper() -> u32 { let e = Engine::new(x); e.run(); crate::util::log(); store::open(); 1 }
macro_rules! shout { () => {} }
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn t() { shout!(); helper(); assert_eq!(helper(), 1); super::helper(); let helper = 1; }
}
mod sealed { fn f() { helper(); } }
"#,
    );
    let engine = facts.symbol("Engine");
    assert_eq!(engine.doc.as_deref(), Some("An engine. Runs."));
    assert!(engine.exported);
    facts.symbol("Engine::run");
    facts.symbol("Engine::fmt~2");
    facts.symbol("super::Remote::go");
    assert_eq!(facts.symbol("Job").visibility, Visibility::Internal);
    assert_eq!(facts.root("self::store::save"), "self:Engine");
    assert_eq!(facts.root("self::check"), "self:Engine");
    assert_eq!(facts.root("e::run"), "typed:symbol:Engine");
    assert_eq!(facts.root("store::open"), "import:crate");
    assert!(facts.imports.iter().any(|i| i.specifier == "crate::util"));
    assert!(
        facts
            .imports
            .iter()
            .any(|i| i.specifier == "child" && i.reexport)
    );
    assert!(
        facts
            .references
            .iter()
            .any(|r| r.in_macro && r.text == "helper" && r.kind == ReferenceKind::Calls)
    );
    // `super::helper` from an inline module points back at this file.
    assert!(
        facts
            .imports
            .iter()
            .any(|i| i.specifier == "self" && i.kind == ImportKind::Named("helper".into()))
    );
    // `sealed` does not import its parent, so the name is not visible there.
    let sealed = facts
        .references
        .iter()
        .find(|r| {
            r.source
                .is_some_and(|s| facts.symbols[s as usize].local_id == "sealed::f")
        })
        .unwrap();
    assert_eq!(facts.describe(&sealed.root), "free:helper");
}

#[test]
fn rust_metrics() {
    let facts = parse(
        Language::Rust,
        r#"
fn f(a: u32, b: bool) {
    if a > 1 && b { loop { break; } } else if b { }
    match a { 1 => {}, 2 | 3 => {}, _ => {} }
    for _ in 0..a { while b {} }
}
"#,
    );
    let metrics = facts.symbol("f").metrics.unwrap();
    // 1 + if + && + loop + else-if + 2 arms + for + while
    assert_eq!(metrics.cyclomatic, 9);
    assert_eq!(metrics.max_nesting, 2);
}
