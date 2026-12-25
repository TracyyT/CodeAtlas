#![allow(dead_code, clippy::unwrap_used, clippy::panic)]

use codeatlas_core::{Binding, FileFacts, Language, ReferenceFact, Root, SymbolFact};

pub fn parse(language: Language, source: &str) -> FileFacts {
    codeatlas_parser::parse(language, source).unwrap()
}

pub trait Facts {
    fn symbol(&self, qualified: &str) -> &SymbolFact;
    fn names(&self) -> Vec<String>;
    fn reference(&self, text: &str) -> &ReferenceFact;
    /// Renders a reference's root as `symbol:x`, `import:x`, and so on.
    fn root(&self, text: &str) -> String;
    fn describe(&self, root: &Root) -> String;
}

impl Facts for FileFacts {
    fn symbol(&self, qualified: &str) -> &SymbolFact {
        self.symbols
            .iter()
            .find(|s| s.local_id == qualified)
            .unwrap_or_else(|| panic!("no symbol {qualified}; have {:?}", self.names()))
    }

    fn names(&self) -> Vec<String> {
        self.symbols
            .iter()
            .map(|s| format!("{} {}", s.kind.label(), s.local_id))
            .collect()
    }

    fn reference(&self, text: &str) -> &ReferenceFact {
        self.references
            .iter()
            .find(|r| r.text == text)
            .unwrap_or_else(|| {
                let all: Vec<_> = self.references.iter().map(|r| &r.text).collect();
                panic!("no reference {text}; have {all:?}")
            })
    }

    fn root(&self, text: &str) -> String {
        self.describe(&self.reference(text).root)
    }

    fn describe(&self, root: &Root) -> String {
        match root {
            Root::Bound(bindings) => bindings
                .iter()
                .map(|b| match b {
                    Binding::Symbol(i) => {
                        format!("symbol:{}", self.symbols[*i as usize].local_id)
                    }
                    Binding::Import(i) => {
                        let import = &self.imports[*i as usize];
                        format!("import:{}", import.specifier)
                    }
                })
                .collect::<Vec<_>>()
                .join("|"),
            Root::SelfOf(i) => format!("self:{}", self.symbols[*i as usize].local_id),
            Root::SuperOf(i) => format!("super:{}", self.symbols[*i as usize].local_id),
            Root::Typed(ty) => format!("typed:{}", self.describe(&ty.root)),
            Root::Free { name, .. } => format!("free:{name}"),
            Root::Opaque => "opaque".into(),
            Root::Expression => "expression".into(),
        }
    }
}
