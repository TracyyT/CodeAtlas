//! Lexical scopes and unresolved paths collected during extraction.

use std::collections::HashMap;

pub type ScopeId = usize;

/// First segment of a path before scope lookup.
#[derive(Debug, Clone, PartialEq)]
pub enum RawRoot {
    Name(String),
    /// Bound to a specific import regardless of scope.
    Import(u32),
    SelfOf(u32),
    SuperOf(u32),
    /// `this` outside a known type.
    Opaque,
    Expression,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RawPath {
    pub root: RawRoot,
    pub members: Vec<String>,
}

impl RawPath {
    pub fn name(name: impl Into<String>) -> Self {
        Self {
            root: RawRoot::Name(name.into()),
            members: Vec::new(),
        }
    }

    /// Builds a path from `a`, `b`, `c` for `a.b.c`.
    pub fn segments(mut parts: Vec<String>) -> Option<Self> {
        if parts.is_empty() {
            return None;
        }
        let root = RawRoot::Name(parts.remove(0));
        Some(Self {
            root,
            members: parts,
        })
    }

    pub fn expression() -> Self {
        Self {
            root: RawRoot::Expression,
            members: Vec::new(),
        }
    }

    pub fn member(mut self, name: impl Into<String>) -> Self {
        self.members.push(name.into());
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypeHint {
    pub path: RawPath,
    pub evidence: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Decl {
    Symbol(u32),
    Import(u32),
    /// A receiver parameter such as Python's `self`.
    SelfOf(u32),
    Local(Option<TypeHint>),
}

#[derive(Debug, Default)]
struct Scope {
    parent: Option<ScopeId>,
    names: HashMap<String, Vec<Decl>>,
    globs: Vec<u32>,
    /// Names of enclosing scopes are not visible, as in Rust modules.
    opaque: bool,
    function: bool,
}

#[derive(Debug)]
pub struct Scopes(Vec<Scope>);

impl Default for Scopes {
    fn default() -> Self {
        Self(vec![Scope {
            function: true,
            ..Scope::default()
        }])
    }
}

/// Result of looking a name up through the enclosing scopes.
pub enum Lookup<'a> {
    Found(ScopeId, &'a [Decl]),
    /// Not declared; the glob imports visible from here may provide it.
    Missing(Vec<u32>),
}

impl Scopes {
    pub const ROOT: ScopeId = 0;

    pub fn push(&mut self, parent: ScopeId, function: bool) -> ScopeId {
        self.0.push(Scope {
            parent: Some(parent),
            function,
            ..Scope::default()
        });
        self.0.len() - 1
    }

    pub fn push_opaque(&mut self, parent: ScopeId) -> ScopeId {
        let id = self.push(parent, true);
        self.0[id].opaque = true;
        id
    }

    /// Makes the enclosing scope visible, as `use super::*` does.
    pub fn open(&mut self, scope: ScopeId) {
        self.0[scope].opaque = false;
    }

    pub fn declare(&mut self, scope: ScopeId, name: &str, decl: Decl) {
        let entry = self.0[scope].names.entry(name.to_owned()).or_default();
        if !entry.contains(&decl) {
            entry.push(decl);
        }
    }

    pub fn declared(&self, scope: ScopeId, name: &str) -> &[Decl] {
        self.0[scope].names.get(name).map_or(&[], Vec::as_slice)
    }

    pub fn add_glob(&mut self, scope: ScopeId, import: u32) {
        self.0[scope].globs.push(import);
    }

    /// Nearest enclosing function or module scope, where hoisted names live.
    pub fn function_scope(&self, mut scope: ScopeId) -> ScopeId {
        while !self.0[scope].function {
            match self.0[scope].parent {
                Some(parent) => scope = parent,
                None => break,
            }
        }
        scope
    }

    pub fn lookup(&self, scope: ScopeId, name: &str) -> Lookup<'_> {
        let mut globs = Vec::new();
        let mut current = Some(scope);
        while let Some(id) = current {
            let scope = &self.0[id];
            if let Some(decls) = scope.names.get(name) {
                return Lookup::Found(id, decls);
            }
            globs.extend_from_slice(&scope.globs);
            current = if scope.opaque { None } else { scope.parent };
        }
        Lookup::Missing(globs)
    }
}
