#![allow(clippy::unwrap_used, clippy::panic)]
//! Checks the fixture repositories against relationships worked out by hand.

mod support;

use codeatlas_graph::{EdgeKind, UnresolvedReason};
use support::{fixture, load};

#[test]
fn typescript_webapp() {
    let p = load(&fixture("typescript/webapp"));
    p.assert_edges(&[
        // Aliased import, and a re-export through a barrel file.
        "src/auth/middleware.ts#authMiddleware calls src/auth/token.ts#validateToken [resolved]",
        "src/services/user-service.ts#UserService.currentUser calls src/auth/token.ts#validateToken [resolved]",
        "src/routes/admin.ts#adminPanel calls src/auth/token.ts#validateToken [resolved]",
        // Path alias.
        "src/main.ts calls src/routes/dashboard.ts#registerDashboard [resolved]",
        // Method calls on typed receivers and fields.
        "src/routes/dashboard.ts#dashboardRoutes.home calls src/services/user-service.ts#UserService.currentUser [inferred]",
        "src/domain/user.ts#Account.load calls src/infrastructure/user-store.ts#UserStore.find [inferred]",
        // Inherited method.
        "src/domain/user.ts#Account.summary calls src/domain/user.ts#Entity.describe [resolved]",
        // Unrelated functions with the same name stay apart.
        "src/reports/monthly.ts#buildReport calls src/reports/monthly.ts#format [resolved]",
        "src/util/audit.ts#audit calls src/util/format.ts#format [resolved]",
        "src/main.ts#loadReports calls src/reports/monthly.ts#buildReport [resolved]",
    ]);
    assert!(
        p.file_edges()
            .contains(&"src/main.ts dynamic_import src/reports/monthly.ts [resolved]".into())
    );
    assert!(
        !p.symbol_edges()
            .iter()
            .any(|e| e.contains("instantiates") && e.contains("#Next"))
    );

    let edge = p.edge(
        "src/routes/admin.ts#adminPanel",
        "src/auth/token.ts#validateToken",
    );
    assert_eq!(
        edge.explanation.as_deref(),
        Some("re-exported through `src/auth/index.ts`")
    );
    assert_eq!(edge.location.range.start.line, 14);

    let problems: Vec<_> = p
        .links
        .unresolved()
        .filter(|u| u.reason.is_problem())
        .map(|u| (u.name.as_str(), u.reason))
        .collect();
    assert_eq!(
        problems,
        [
            ("./not-there", UnresolvedReason::MissingModule),
            (
                "missingHelper from ../util/format",
                UnresolvedReason::MissingName
            ),
            ("gone", UnresolvedReason::MissingModule),
            ("missingHelper", UnresolvedReason::MissingName),
        ]
    );

    let broken = &p.index.files["src/reports/broken.ts"].facts;
    assert!(!broken.syntax_errors.is_empty());
    assert!(broken.symbols.iter().any(|s| s.name == "stillFound"));
}

#[test]
fn typescript_cycles() {
    let p = load(&fixture("typescript/webapp"));
    let members = |cycles: Vec<codeatlas_graph::Cycle>| -> Vec<Vec<String>> {
        cycles
            .into_iter()
            .map(|c| c.members.iter().map(ToString::to_string).collect())
            .collect()
    };
    assert_eq!(
        members(p.files.cycles(|_| true)),
        [
            vec!["src/domain/user.ts", "src/infrastructure/user-store.ts"],
            vec!["src/util/audit.ts", "src/util/format.ts"],
        ]
    );
    // One direction of the first cycle is `import type`.
    assert_eq!(
        members(p.files.cycles(|e| !e.type_only)),
        [["src/util/audit.ts", "src/util/format.ts"]]
    );
}

#[test]
fn commonjs_app() {
    let p = load(&fixture("javascript/commonjs-app"));
    p.assert_edges(&[
        "index.js#server calls lib/server.js#createServer [resolved]",
        "index.js calls lib/logger.js#info [resolved]",
        "lib/server.js#createServer calls lib/logger.js#info [resolved]",
        "lib/server.js#createServer instantiates lib/view.jsx#View [resolved]",
        "lib/view.jsx#View.render renders lib/button.js#Button [resolved]",
    ]);
}

#[test]
fn python_service() {
    let p = load(&fixture("python/service"));
    p.assert_edges(&[
        "app/models.py#Order extends app/models.py#Model [resolved]",
        "app/service.py#OrderService.create instantiates app/models.py#Order [resolved]",
        // `save` is defined on the base class.
        "app/service.py#OrderService.create calls app/models.py#Model.save [inferred]",
        "app/service.py#OrderService.create calls app/repository.py#OrderRepository.add [inferred]",
        "app/service.py#OrderService.create calls app/pricing.py#with_tax [resolved]",
        "app/service.py#OrderService.create calls app/models.py#persist [resolved]",
        // A directory without `__init__.py`.
        "app/service.py#OrderService.create calls app/plugins/loader.py#load [resolved]",
        "main.py instantiates app/service.py#OrderService [resolved]",
    ]);
    let edge = p.edge(
        "app/service.py#OrderService.create",
        "app/models.py#Model.save",
    );
    let why = edge.explanation.as_deref().unwrap();
    assert!(
        why.contains("constructed with `Order(…)`") && why.contains("inherited from `Model`"),
        "{why}"
    );
    assert!(
        p.unresolved()
            .iter()
            .any(|u| u == "main.py: app.nowhere MissingModule")
    );
    let guarded = p
        .files
        .edges()
        .iter()
        .find(|e| &*e.source == "app/repository.py")
        .unwrap();
    assert!(guarded.type_only);
}

#[test]
fn rust_workspace() {
    let p = load(&fixture("rust/workspace"));
    p.assert_edges(&[
        // Across crates, through `pub use`.
        "cli/src/main.rs#main uses_type engine/src/store/mod.rs#Store [resolved]",
        "cli/src/main.rs#main calls engine/src/lib.rs#open [resolved]",
        // Inside `println!`.
        "cli/src/main.rs#main calls engine/src/store/mod.rs#Store::put [inferred]",
        "engine/src/codec.rs#Plain implements engine/src/codec.rs#Codec [resolved]",
        "engine/src/store/mod.rs#Store::put calls engine/src/codec.rs#Plain::encode [inferred]",
        "engine/src/store/mod.rs#Store::put calls engine/src/codec.rs#checksum [resolved]",
        "engine/src/store/mod.rs#tests::puts calls engine/src/store/mod.rs#Store::new [resolved]",
    ]);
    assert!(
        p.edge("cli/src/main.rs#main", "engine/src/store/mod.rs#Store::put")
            .explanation
            .as_deref()
            .unwrap()
            .contains("macro")
    );
    assert!(
        p.files
            .edges()
            .iter()
            .any(|e| e.kind == EdgeKind::DeclaresModule)
    );
}
