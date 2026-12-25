use codeatlas_core::{ExportTarget, FileFacts, ReferenceKind};
use std::collections::HashMap;

/// Lookup tables derived from one file's facts.
#[derive(Debug, Default)]
pub(crate) struct Tables {
    /// Export name to positions in `exports`.
    pub exports: HashMap<String, Vec<u32>>,
    /// Imports whose exports are all re-exported.
    pub stars: Vec<u32>,
    pub children: Vec<Vec<u32>>,
    /// `extends` and `implements` references of each type.
    pub heritage: HashMap<u32, Vec<u32>>,
    /// Positions in `types`, by symbol.
    pub types: HashMap<u32, Vec<u32>>,
}

impl Tables {
    pub fn new(facts: &FileFacts) -> Self {
        let mut tables = Self {
            children: vec![Vec::new(); facts.symbols.len()],
            ..Self::default()
        };
        for (i, export) in facts.exports.iter().enumerate() {
            match export.target {
                ExportTarget::AllOf(import) => tables.stars.push(import),
                _ => tables
                    .exports
                    .entry(export.name.clone())
                    .or_default()
                    .push(i as u32),
            }
        }
        for (i, symbol) in facts.symbols.iter().enumerate() {
            if let Some(parent) = symbol.parent {
                tables.children[parent as usize].push(i as u32);
            }
        }
        for (i, reference) in facts.references.iter().enumerate() {
            if let (Some(source), ReferenceKind::Extends | ReferenceKind::Implements) =
                (reference.source, reference.kind)
            {
                tables.heritage.entry(source).or_default().push(i as u32);
            }
        }
        for (i, fact) in facts.types.iter().enumerate() {
            tables.types.entry(fact.symbol).or_default().push(i as u32);
        }
        tables
    }
}
