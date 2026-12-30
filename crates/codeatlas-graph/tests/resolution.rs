#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use codeatlas_core::Resolution;
use support::project;

#[test]
fn module_lookup_rules() {
    let p = project(&[
        (
            "a.ts",
            "import x from './dir'; import {b} from './b.js'; import {c} from './c'; import {d} from '../outside'; x; b; c; d;",
        ),
        ("dir/index.tsx", "export default function X() {}"),
        ("b.ts", "export const b = 1;"),
        ("c.d.ts", "export const c: number;"),
    ]);
    assert_eq!(
        p.file_edges(),
        [
            "a.ts imports b.ts [resolved]",
            "a.ts imports c.d.ts [resolved]",
            "a.ts imports dir/index.tsx [resolved]",
        ]
    );
    assert!(
        p.unresolved()
            .iter()
            .any(|u| u == "a.ts: ../outside MissingModule")
    );
}

#[test]
fn path_aliases_follow_extends_and_specificity() {
    let p = project(&[
        (
            "tsconfig.base.json",
            r#"{"compilerOptions":{"baseUrl":".","paths":{"@/*":["src/*"],"@/ui/*":["ui/*"],"*":["types/*"]}}}"#,
        ),
        ("tsconfig.json", r#"{"extends":"./tsconfig.base.json"}"#),
        (
            "src/a.ts",
            "import {u} from '@/ui/u'; import {v} from '@/v'; import r from 'react'; import '@/missing'; u; v; r;",
        ),
        ("ui/u.ts", "export const u = 1;"),
        ("src/ui/u.ts", "export const u = 1;"),
        ("src/v.ts", "export const v = 1;"),
    ]);
    assert_eq!(
        p.file_edges(),
        [
            "src/a.ts imports src/v.ts [resolved]",
            "src/a.ts imports ui/u.ts [resolved]",
        ]
    );
    let unresolved = p.unresolved();
    assert!(
        unresolved.contains(&"src/a.ts: react External".into()),
        "{unresolved:?}"
    );
    assert!(unresolved.contains(&"src/a.ts: @/missing MissingModule".into()));
}

#[test]
fn workspace_packages_are_inferred() {
    let p = project(&[
        (
            "packages/ui/package.json",
            r#"{"name":"@acme/ui","main":"dist/index.js","exports":{".":"./dist/index.js","./button":"./src/button.ts"}}"#,
        ),
        ("packages/ui/src/index.ts", "export * from './button';"),
        ("packages/ui/src/button.ts", "export function button() {}"),
        (
            "apps/web/main.ts",
            "import {button} from '@acme/ui'; import {button as b2} from '@acme/ui/button'; button(); b2();",
        ),
    ]);
    let edge = p.edge("apps/web/main.ts", "packages/ui/src/button.ts#button");
    assert_eq!(edge.resolution, Resolution::Inferred);
    assert_eq!(edge.occurrences, 2);
    assert!(edge.explanation.as_deref().unwrap().contains("@acme/ui"));
}

/// Packages of a monorepo usually list each other as dependencies.
#[test]
fn declared_dependencies_can_be_workspace_packages() {
    let p = project(&[
        ("tsconfig.json", r#"{"compilerOptions":{"baseUrl":"."}}"#),
        (
            "packages/ui/package.json",
            r#"{"name":"@acme/ui","exports":{".":{"acme-source":"./src/index.ts","default":"./dist/index.js"}}}"#,
        ),
        ("packages/ui/src/index.ts", "export function button() {}"),
        (
            "apps/web/package.json",
            r#"{"name":"web","dependencies":{"@acme/ui":"workspace:*","react":"19"}}"#,
        ),
        (
            "apps/web/main.ts",
            "import {button} from '@acme/ui'; import {useState} from 'react'; button(); useState();",
        ),
    ]);
    let edge = p.edge("apps/web/main.ts", "packages/ui/src/index.ts#button");
    assert_eq!(edge.resolution, Resolution::Inferred);
    let unresolved = p.unresolved();
    assert!(
        unresolved.contains(&"apps/web/main.ts: react External".into()),
        "{unresolved:?}"
    );
}

/// A name may be declared in the part of a file that could not be read.
#[test]
fn names_in_damaged_files_are_not_missing() {
    let p = project(&[
        ("damaged.ts", "export const a = 1;\nexport function ( {"),
        ("sound.ts", "export const b = 1;"),
        ("index.ts", "export * from './damaged';"),
        (
            "use.ts",
            "import { x } from './damaged'; import { y } from './index'; import { z } from './sound';",
        ),
    ]);
    let unresolved = p.unresolved();
    let missing: Vec<_> = unresolved
        .iter()
        .filter(|u| u.ends_with("MissingName"))
        .collect();
    assert_eq!(missing.len(), 1, "{unresolved:?}");
    assert!(missing[0].contains("sound"), "{unresolved:?}");
}

#[test]
fn conflicting_star_exports_are_ambiguous() {
    let p = project(&[
        ("a.ts", "export const same = 1;"),
        ("b.ts", "export const same = 2;"),
        ("index.ts", "export * from './a'; export * from './b';"),
        (
            "use.ts",
            "import { same } from './index'; export function f() { return same; }",
        ),
    ]);
    for target in ["a.ts#same", "b.ts#same"] {
        let edge = p.edge("use.ts#f", target);
        assert_eq!(edge.resolution, Resolution::Ambiguous);
        assert!(
            edge.explanation
                .as_deref()
                .unwrap()
                .contains("2 declarations")
        );
    }
}

#[test]
fn circular_reexports_terminate() {
    let p = project(&[
        ("a.ts", "export * from './b'; export const x = 1;"),
        ("b.ts", "export * from './a'; export { y } from './a';"),
        ("c.ts", "import { x, y, z } from './b'; x; y; z;"),
    ]);
    p.edge("c.ts", "a.ts#x");
    assert!(
        p.unresolved()
            .iter()
            .any(|u| u.starts_with("c.ts: z from ./b MissingName"))
    );
}

#[test]
fn same_name_without_import_is_not_linked() {
    let p = project(&[
        (
            "a.ts",
            "export function save() {} export class Repo { save() {} }",
        ),
        (
            "b.ts",
            "export function run(thing: any) { save(); thing.save(); }",
        ),
    ]);
    assert!(p.symbol_edges().is_empty(), "{:?}", p.symbol_edges());
    assert_eq!(
        p.unresolved(),
        [
            "b.ts#run: save UnknownName",
            "b.ts#run: thing.save UnknownReceiver"
        ]
    );
}

#[test]
fn inheritance_across_files_and_cycles() {
    let p = project(&[
        ("base.ts", "export class Base { ping() {} }"),
        (
            "mid.ts",
            "import { Base } from './base'; export class Mid extends Base { constructor() { super(); super.ping(); } }",
        ),
        (
            "top.ts",
            "import { Mid } from './mid'; class Top extends Mid { go() { this.ping(); this.nope(); } }",
        ),
        (
            "loop.ts",
            "class A extends B { f() { this.x(); } } class B extends A {}",
        ),
    ]);
    p.assert_edges(&[
        "top.ts#Top.go calls base.ts#Base.ping [resolved]",
        "mid.ts#Mid.constructor calls base.ts#Base.ping [resolved]",
        "mid.ts#Mid.constructor instantiates base.ts#Base [resolved]",
    ]);
    assert!(
        p.unresolved()
            .contains(&"top.ts#Top.go: this.nope UnknownMember".into())
    );
}

#[test]
fn unknown_members_link_to_their_receiver() {
    let p = project(&[
        (
            "config.ts",
            "export const config = load(); export enum Color { Red }",
        ),
        (
            "use.ts",
            "import { config, Color } from './config'; export const f = () => { config.get('x'); return Color.Red; };",
        ),
    ]);
    let edge = p.edge("use.ts#f", "config.ts#config");
    assert_eq!(edge.kind.id(), "references");
    assert!(edge.explanation.as_deref().unwrap().contains("`get`"));
    p.edge("use.ts#f", "config.ts#Color");
}

#[test]
fn module_level_instances_expose_methods() {
    let p = project(&[
        (
            "svc.ts",
            "class Service { run() {} } export const service = new Service();",
        ),
        ("use.ts", "import { service } from './svc'; service.run();"),
    ]);
    let edge = p.edge("use.ts", "svc.ts#Service.run");
    assert_eq!(edge.resolution, Resolution::Inferred);
}

#[test]
fn python_relative_and_source_root_imports() {
    let p = project(&[
        ("src/pkg/__init__.py", ""),
        (
            "src/pkg/a.py",
            "from ..other import x\nfrom .sub import b\nfrom pkg.sub.b import go\nb.go()\n",
        ),
        ("src/pkg/sub/__init__.py", ""),
        ("src/pkg/sub/b.py", "def go(): pass\n"),
        ("src/other.py", "x = 1\n"),
        ("tests/test_a.py", "from pkg.a import x\nprint(x)\n"),
    ]);
    p.edge("src/pkg/a.py", "src/pkg/sub/b.py#go");
    p.edge("src/pkg/a.py", "src/other.py#x");
    let edge = p.edge("tests/test_a.py", "src/other.py#x");
    assert_eq!(edge.resolution, Resolution::Inferred);
    assert!(edge.explanation.as_deref().unwrap().contains("`src`"));
}

#[test]
fn python_competing_definitions_are_ambiguous() {
    let p = project(&[
        (
            "m.py",
            "if x:\n    def f(): pass\nelse:\n    def f(): pass\n",
        ),
        ("u.py", "from m import f\nf()\n"),
    ]);
    assert_eq!(p.edge("u.py", "m.py#f").resolution, Resolution::Ambiguous);
    assert_eq!(p.edge("u.py", "m.py#f~2").resolution, Resolution::Ambiguous);
}

#[test]
fn rust_globs_enums_and_nested_modules() {
    let p = project(&[
        ("Cargo.toml", "[package]\nname = \"x\"\n"),
        (
            "src/lib.rs",
            "mod kinds; mod a; pub mod outer { pub fn inner() {} }",
        ),
        (
            "src/kinds.rs",
            "pub enum Kind { One } impl Kind { pub fn id(&self) {} } pub fn free() {}",
        ),
        (
            "src/a.rs",
            "mod deep;\nuse crate::kinds::*;\nfn f(k: &Kind) { k.id(); free(); let _ = Kind::One; crate::outer::inner(); }",
        ),
        (
            "src/a/deep.rs",
            "use super::super::kinds::Kind;\nfn g() -> Kind { Kind::One }",
        ),
    ]);
    p.assert_edges(&[
        "src/a.rs#f calls src/kinds.rs#Kind::id [inferred]",
        "src/a.rs#f calls src/kinds.rs#free [inferred]",
        "src/a.rs#f references src/kinds.rs#Kind [inferred]",
        "src/a.rs#f calls src/lib.rs#outer::inner [resolved]",
        "src/a/deep.rs#g uses_type src/kinds.rs#Kind [resolved]",
    ]);
}

#[test]
fn import_aliases_forward_their_target() {
    let p = project(&[
        (
            "api.d.ts",
            "export class Range {} export namespace deep { export class Inner {} }",
        ),
        (
            "severity.ts",
            "export enum Severity { Error } export namespace Severity { export function label() {} }",
        ),
        (
            "types.ts",
            "import * as api from './api'; import Base from './base'; import { Severity as S } from './severity';\n\
             export import Range = api.Range; export import Level = S; export import Inner = api.deep.Inner;",
        ),
        ("base.ts", "export default class Base {}"),
        (
            "use.ts",
            "import { Range, Level, Inner } from './types';\n\
             export function f() { new Range(); new Inner(); return Level.Error; } export function g() { Level.label(); }",
        ),
    ]);
    p.assert_edges(&[
        "use.ts#f instantiates api.d.ts#Range [resolved]",
        "use.ts#f references severity.ts#Severity [resolved]",
        "use.ts#g calls severity.ts#Severity.label [resolved]",
        "types.ts imports severity.ts#Severity [resolved]",
        "types.ts#Inner references api.d.ts#deep.Inner [resolved]",
    ]);
    assert_eq!(p.unresolved(), Vec::<String>::new());
}

#[test]
fn export_assignment_members_are_not_reported_missing() {
    let p = project(&[
        ("shim.ts", "const shim = { a: 1 }; export = shim;"),
        (
            "ns.ts",
            "namespace ns { export function run() {} } export = ns;",
        ),
        (
            "use.ts",
            "import { other } from './shim'; import { run } from './ns'; export function f() { run(); other(); }",
        ),
    ]);
    p.assert_edges(&["use.ts#f calls ns.ts#ns.run [resolved]"]);
    assert!(
        !p.unresolved().iter().any(|u| u.contains("Missing")),
        "{:?}",
        p.unresolved()
    );
}

#[test]
fn existing_but_unanalyzed_modules_are_not_missing() {
    let p = project(&[
        ("gen.ts", "// @generated\nexport const g = 1;"),
        (
            "tool/package.json",
            r#"{"name":"tool","main":"./out/index.js"}"#,
        ),
        ("tool/src/index.ts", "export function run() {}"),
        (
            "use/main.ts",
            "import { g } from '../gen'; import { run } from '../tool'; import '../dist/x.js'; import './script.ps1'; import '../schema.generated.js'; g; run();",
        ),
        ("schema.generated.ts", "export const s = 1;"),
    ]);
    assert!(
        !p.unresolved().iter().any(|u| u.contains("Missing")),
        "{:?}",
        p.unresolved()
    );
    let edge = p.edge("use/main.ts", "tool/src/index.ts#run");
    assert_eq!(edge.resolution, Resolution::Inferred);
}

#[test]
fn reexports_may_pass_through_the_same_module_twice() {
    let p = project(&[
        ("Cargo.toml", "[package]\nname = \"app\""),
        (
            "src/main.rs",
            "mod flags;\nmod search;\nuse crate::flags::Mode;\nfn search(m: Mode) {}\nfn main() { search(Mode::new()); }",
        ),
        ("src/search.rs", "pub fn go() {}"),
        (
            "src/flags/mod.rs",
            "mod low;\npub use crate::flags::low::Mode;",
        ),
        (
            "src/flags/low.rs",
            "pub struct Mode;\nimpl Mode { pub fn new() -> Self { Mode } }",
        ),
    ]);
    p.assert_edges(&[
        "src/main.rs#main calls src/flags/low.rs#Mode::new [resolved]",
        "src/main.rs#main calls src/main.rs#search [resolved]",
    ]);
}

#[test]
fn python_submodules_can_share_a_package_level_name() {
    let p = project(&[
        ("pkg/__init__.py", "from . import json as json\n"),
        ("pkg/json/__init__.py", "def dumps(): pass\n"),
        (
            "use.py",
            "from pkg import json\n\ndef f():\n    json.dumps()\n",
        ),
    ]);
    p.assert_edges(&["use.py#f calls pkg/json/__init__.py#dumps [resolved]"]);
    assert_eq!(p.unresolved(), Vec::<String>::new());
}

#[test]
fn declaration_files_supply_types_and_implicit_exports() {
    let p = project(&[
        ("lib.js", "export function parse() {}"),
        (
            "lib.d.ts",
            "export interface Token {} export function parse(): Token;",
        ),
        (
            "messages.d.ts",
            "interface KeyEvent { key: string } type Other = KeyEvent;",
        ),
        (
            "use.ts",
            "import { parse, Token } from './lib.js'; import { KeyEvent } from './messages.js';\n\
             export function f(t: Token, k: KeyEvent) { parse(); }",
        ),
    ]);
    p.assert_edges(&[
        "use.ts#f calls lib.js#parse [resolved]",
        "use.ts#f uses_type lib.d.ts#Token [resolved]",
        "use.ts#f uses_type messages.d.ts#KeyEvent [resolved]",
    ]);
}

#[test]
fn exported_require_bindings_are_exports() {
    let p = project(&[
        (
            "pkg.ts",
            "export const pkg = require('./package.json'); export const other = require('./other');",
        ),
        ("other.ts", "export function run() {}"),
        ("package.json", "{}"),
        (
            "use.ts",
            "import { pkg, other } from './pkg'; export function f() { other.run(); return pkg.version; }",
        ),
    ]);
    p.assert_edges(&["use.ts#f calls other.ts#run [resolved]"]);
    assert!(
        !p.unresolved().iter().any(|u| u.contains("Missing")),
        "{:?}",
        p.unresolved()
    );
}
