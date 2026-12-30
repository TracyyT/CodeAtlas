#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use codeatlas_core::{ExportTarget, ImportKind, Language, ReferenceKind, SymbolKind, Visibility};
use support::{Facts, parse};

const TS: Language = Language::TypeScript;

#[test]
fn extracts_declarations() {
    let facts = parse(
        TS,
        r#"
/** Adds numbers. */
export function add(a: number, b: number): number { return a + b; }
const LIMIT = 10;
let counter = 0;
export const arrow = async (x: string) => x;
export interface Shape { area(): number; name: string }
type Id = string | number;
enum Color { Red, Green }
export abstract class Base { abstract run(): void; }
export class Circle extends Base implements Shape {
  #secret = 1;
  private helper() {}
  area(): number { return 1; }
  handler = () => this.area();
}
namespace Geo { export function dist() {} }
export default function () { return LIMIT; }
"#,
    );
    let names = facts.names();
    for expected in [
        "function add",
        "constant LIMIT",
        "variable counter",
        "function arrow",
        "interface Shape",
        "method Shape.area",
        "type Id",
        "enum Color",
        "class Base",
        "method Base.run",
        "class Circle",
        "method Circle.helper",
        "method Circle.handler",
        "module Geo",
        "function Geo.dist",
        "function default",
    ] {
        assert!(names.iter().any(|n| n == expected), "{expected}: {names:?}");
    }
    let add = facts.symbol("add");
    assert!(add.exported);
    assert_eq!(add.doc.as_deref(), Some("Adds numbers."));
    assert_eq!(add.signature, "function add(a: number, b: number): number");
    assert_eq!(add.range.start.line, 3);
    assert_eq!(add.metrics.unwrap().parameters, 2);
    assert!(!facts.symbol("LIMIT").exported);
    assert_eq!(
        facts.symbol("Circle.helper").visibility,
        Visibility::Private
    );
    assert_eq!(facts.root("this.area"), "self:Circle");
    assert_eq!(facts.reference("Base").kind, ReferenceKind::Extends);
    assert_eq!(facts.reference("Shape").kind, ReferenceKind::Implements);
    assert!(facts.syntax_errors.is_empty());
}

#[test]
fn records_every_import_form() {
    let facts = parse(
        TS,
        r#"
import def, { a, b as c, type T } from "./m";
import * as ns from "./ns";
import type { U } from "./types";
import "./effect";
import legacy = require("./legacy");
const cjs = require("./cjs");
const { x, y: z } = require("./parts");
const lazy = () => import("./lazy");
import(`./computed/${a}`);
"#,
    );
    let summary: Vec<_> = facts
        .imports
        .iter()
        .map(|i| {
            (
                i.specifier.as_str(),
                i.kind.clone(),
                i.local.as_deref(),
                i.type_only,
            )
        })
        .collect();
    let named = |n: &str| ImportKind::Named(n.into());
    assert_eq!(
        summary,
        vec![
            ("./m", named("default"), Some("def"), false),
            ("./m", named("a"), Some("a"), false),
            ("./m", named("b"), Some("c"), false),
            ("./m", named("T"), Some("T"), true),
            ("./ns", ImportKind::Namespace, Some("ns"), false),
            ("./types", named("U"), Some("U"), true),
            ("./effect", ImportKind::SideEffect, None, false),
            ("./legacy", ImportKind::Namespace, Some("legacy"), false),
            ("./cjs", ImportKind::Namespace, Some("cjs"), false),
            ("./parts", named("x"), Some("x"), false),
            ("./parts", named("y"), Some("z"), false),
            ("./lazy", ImportKind::Dynamic, None, false),
            ("", ImportKind::Dynamic, None, false),
        ]
    );
}

#[test]
fn records_every_export_form() {
    let facts = parse(
        TS,
        r#"
const one = 1, two = 2;
export { one, two as deux };
export { a as b } from "./a";
export * from "./star";
export * as ns from "./ns";
export default one;
"#,
    );
    let names: Vec<_> = facts.exports.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["one", "deux", "b", "*", "ns", "default"]);
    assert!(matches!(facts.exports[3].target, ExportTarget::AllOf(_)));
    assert!(facts.symbol("two").exported);
    assert!(facts.imports.iter().all(|i| i.reexport));
}

#[test]
fn commonjs_exports() {
    let facts = parse(
        Language::JavaScript,
        r#"
function a() {}
module.exports = { a, b: a, c() { return a(); }, d: () => 1, e: 5 };
exports.f = function () {};
"#,
    );
    let mut names: Vec<_> = facts.exports.iter().map(|e| e.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["a", "b", "c", "d", "default", "e", "f"]);
    assert_eq!(facts.symbol("f").kind, SymbolKind::Function);
}

#[test]
fn shadowed_names_do_not_bind_to_outer_declarations() {
    let facts = parse(
        TS,
        r#"
import { load } from "./load";
function send() {}
export function outer(send: () => void) {
  send();
  { const load = 1; use(load); }
}
export function other() { send(); load(); }
type Callback = (send: string) => void;
"#,
    );
    let roots: Vec<_> = facts
        .references
        .iter()
        .filter(|r| r.text == "send" || r.text == "load")
        .map(|r| facts.describe(&r.root))
        .collect();
    assert_eq!(roots, ["opaque", "symbol:send", "import:./load"]);
}

#[test]
fn receivers_with_known_types() {
    let facts = parse(
        TS,
        r#"
import { Api } from "./api";
class Page {
  private cache: Cache2 | null = null;
  constructor(private readonly api: Api) { this.store = new Store(); }
  go() { this.api.get(); }
}
class Cache2 {}
function f(p: Page, q: Promise<Page>) { p.go(); q.then(); const s = new Page(x); s.go(); }
"#,
    );
    assert_eq!(facts.root("p.go"), "typed:symbol:Page");
    assert_eq!(facts.root("s.go"), "typed:symbol:Page");
    assert_eq!(facts.root("q.then"), "typed:free:Promise");
    let fields: Vec<_> = facts
        .types
        .iter()
        .filter_map(|t| t.field.as_deref().map(|f| (f, facts.describe(&t.ty.root))))
        .collect();
    assert!(
        fields.contains(&("api", "import:./api".into())),
        "{fields:?}"
    );
    assert!(
        fields.contains(&("cache", "symbol:Cache2".into())),
        "{fields:?}"
    );
    assert!(
        fields.contains(&("store", "free:Store".into())),
        "{fields:?}"
    );
}

#[test]
fn jsx_components_and_object_methods() {
    let facts = parse(
        Language::Tsx,
        r#"
import { Button, Menu } from "./ui";
const api = { load() { return 1; }, save: async () => api.load(), n: 1 };
export const App = () => <div onClick={api.save}><Button size={1} /><Menu.Item>x</Menu.Item></div>;
"#,
    );
    assert_eq!(facts.reference("Button").kind, ReferenceKind::Renders);
    assert_eq!(facts.root("Menu.Item"), "import:./ui");
    assert_eq!(facts.symbol("api.load").kind, SymbolKind::Method);
    assert_eq!(facts.root("api.save"), "symbol:api");
    assert!(!facts.references.iter().any(|r| r.text == "div"));
}

#[test]
fn overloads_collapse_into_one_symbol() {
    let facts = parse(
        TS,
        r#"
export function f(a: string): void;
export function f(a: number): void;
export function f(a: unknown) {}
declare function g(a: string): void;
declare function g(a: number): void;
class C { m(a: string): void; m(a: unknown) {} get v() { return 1; } set v(x) {} }
"#,
    );
    let names = facts.names();
    assert_eq!(names.iter().filter(|n| n.ends_with(" f")).count(), 1);
    assert_eq!(names.iter().filter(|n| n.ends_with(" g")).count(), 1);
    assert_eq!(names.iter().filter(|n| n.contains("C.m")).count(), 1);
    assert_eq!(facts.exports.len(), 1);
}

#[test]
fn metrics_follow_documented_rules() {
    let facts = parse(
        TS,
        r#"
function f(a, b, c) {
  if (a && b) { for (const x of c) { while (x) {} } }
  else if (b || c) { return a ? 1 : 2; }
  else { switch (a) { case 1: break; case 2: break; default: } }
  c.map((v) => v ?? 1);
  function inner() { if (a) {} }
}
"#,
    );
    let metrics = facts.symbol("f").metrics.unwrap();
    // 1 + if + && + for + while + else-if + || + ternary + 2 cases + ??
    assert_eq!(metrics.cyclomatic, 11);
    assert_eq!(metrics.max_nesting, 3);
    assert_eq!(metrics.parameters, 3);
    assert_eq!(facts.symbol("f.inner").metrics.unwrap().cyclomatic, 2);
}

#[test]
fn fingerprints_ignore_formatting_and_nested_symbols() {
    let a = parse(TS, "class A { m() { return 1; }\n n() {} }\nrun();");
    let b = parse(
        TS,
        "// note\nclass A {\n  m() { return 2 /* two */; }\n n() {}\n}\n\nrun();",
    );
    assert_eq!(a.symbol("A").fingerprint, b.symbol("A").fingerprint);
    assert_ne!(a.symbol("A.m").fingerprint, b.symbol("A.m").fingerprint);
    assert_eq!(a.symbol("A.n").fingerprint, b.symbol("A.n").fingerprint);
    assert_eq!(a.module_fingerprint, b.module_fingerprint);
    let c = parse(TS, "const t = `a ${x} b`;");
    let d = parse(TS, "const t = `a ${x} c`;");
    assert_ne!(c.symbol("t").fingerprint, d.symbol("t").fingerprint);
}

#[test]
fn survives_malformed_and_hostile_input() {
    let facts = parse(
        TS,
        "export function ok() {}\nfunction broken( { if (\nclass {{{",
    );
    assert!(!facts.syntax_errors.is_empty());
    facts.symbol("ok");
    parse(TS, "");
    parse(TS, "\u{feff}const é = '日本';\r\n");
    let deep = format!("x = {}1{}", "(".repeat(20_000), ")".repeat(20_000));
    let facts = parse(TS, &deep);
    assert!(facts.truncated);
    let chain = format!("x = 1{}", "+a".repeat(20_000));
    parse(TS, &chain);
}

#[test]
fn signatures_on_their_own_line_need_no_semicolon() {
    let facts = parse(
        TS,
        r#"
interface Get {
  <K extends string>(key: K): K[]
  // with a default
  <K, V>(key: K, value: V): V
}
export type * from './types'
export type Env = { a: Get }
"#,
    );
    assert!(facts.syntax_errors.is_empty(), "{:?}", facts.syntax_errors);
    let env = facts.symbol("Env");
    assert!(env.exported);
    assert_eq!((env.range.start.line, env.range.start.column), (8, 8));
    let star = &facts.imports[0];
    assert_eq!(star.specifier, "./types");
    assert!(star.type_only);
}

#[test]
fn real_syntax_errors_are_still_reported() {
    let facts = parse(TS, "export type * from './types'\nfunction broken( {\n");
    assert!(!facts.syntax_errors.is_empty());
}
