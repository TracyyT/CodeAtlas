#![allow(clippy::unwrap_used, clippy::panic)]

use codeatlas_index::CancelToken;
use codeatlas_service::protocol::{Event, Request};
use codeatlas_service::{Service, ServiceError};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
use tempfile::TempDir;

struct Client {
    service: Service,
    events: Receiver<Event>,
}

impl Client {
    fn new() -> Self {
        let (send, events) = channel();
        let sink = Arc::new(move |event| {
            let _ = send.send(event);
        });
        Self {
            service: Service::new(None, sink),
            events,
        }
    }

    fn open(path: &Path) -> Self {
        let client = Self::new();
        client.ok("open", json!({ "path": path }));
        client
    }

    fn call(&self, method: &str, params: Value) -> Result<Value, ServiceError> {
        let mut message = json!({ "method": method });
        if !params.is_null() {
            message["params"] = params;
        }
        let request: Request = serde_json::from_value(message).unwrap();
        self.service.handle(request, &CancelToken::default())
    }

    #[track_caller]
    fn ok(&self, method: &str, params: Value) -> Value {
        self.call(method, params).unwrap()
    }

    #[track_caller]
    fn code(&self, method: &str, params: Value) -> &'static str {
        self.call(method, params).unwrap_err().code()
    }
}

fn webapp() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/typescript/webapp")
}

fn write(root: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

fn ids(view: &Value) -> Vec<&str> {
    let nodes = view["nodes"].as_array().unwrap();
    nodes.iter().map(|n| n["id"].as_str().unwrap()).collect()
}

fn has_edge(view: &Value, source: &str, target: &str) -> bool {
    let edges = view["edges"].as_array().unwrap();
    edges
        .iter()
        .any(|e| e["source"] == source && e["target"] == target)
}

/// Canonical paths on Windows have a prefix that means nothing to users.
#[test]
fn folders_are_shown_in_their_usual_form() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), &[("codeatlas.toml", ""), ("a.ts", "")]);
    let overview = Client::open(dir.path()).ok("overview", Value::Null);
    for (field, path) in [
        ("root", dir.path().to_path_buf()),
        ("config_file", dir.path().join("codeatlas.toml")),
    ] {
        let shown = overview[field].as_str().unwrap();
        assert!(!shown.starts_with(r"\\?\"), "{shown}");
        assert_eq!(
            Path::new(shown).canonicalize().unwrap(),
            path.canonicalize().unwrap()
        );
    }
}

#[test]
fn requests_need_an_open_repository() {
    let client = Client::new();
    for method in ["overview", "refresh", "files", "diagnostics", "branches"] {
        assert_eq!(client.code(method, Value::Null), "no_repository");
    }
    assert_eq!(
        client.code("open", json!({"path": "/missing"})),
        "repository"
    );
}

#[test]
fn a_failed_open_keeps_the_current_repository() {
    let client = Client::open(&webapp());
    assert_eq!(
        client.code("open", json!({"path": "/missing"})),
        "repository"
    );
    let cancelled = CancelToken::default();
    cancelled.cancel();
    let request = serde_json::from_value(json!({"method": "refresh"})).unwrap();
    let error = client.service.handle(request, &cancelled).unwrap_err();
    assert_eq!(error.code(), "cancelled");
    assert_eq!(client.ok("overview", Value::Null)["name"], "webapp");
}

#[test]
fn graph_opens_groups_and_files_on_demand() {
    let client = Client::open(&webapp());
    let closed = client.ok("graph", json!({}));
    assert!(ids(&closed).iter().all(|id| id.starts_with("group:")));
    assert!(has_edge(&closed, "group:src/routes", "group:src/auth"));

    // Order does not matter, and a file inside a closed group stays hidden.
    let open = client.ok(
        "graph",
        json!({"expanded": ["src/auth/token.ts", "group:src/auth", "src/domain/user.ts"]}),
    );
    let shown = ids(&open);
    assert!(shown.contains(&"src/auth/token.ts#validateToken"));
    assert!(!shown.contains(&"src/domain/user.ts"));
    assert!(has_edge(
        &open,
        "src/auth/middleware.ts",
        "src/auth/token.ts#validateToken"
    ));
    let member = open["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "src/auth/token.ts#validateToken")
        .unwrap();
    assert_eq!(member["container"], "src/auth/token.ts");
    // Nothing connects a container to its own contents.
    for edge in open["edges"].as_array().unwrap() {
        let (s, t) = (
            edge["source"].as_str().unwrap(),
            edge["target"].as_str().unwrap(),
        );
        assert!(!t.starts_with(&format!("{s}#")) && !s.starts_with(&format!("{t}#")));
        assert!(shown.contains(&s) && shown.contains(&t));
    }
}

#[test]
fn graph_respects_its_limit() {
    let client = Client::open(&webapp());
    let groups = ids(&client.ok("graph", json!({}))).len();
    let view = client.ok(
        "graph",
        json!({"expanded": ["group:src/auth"], "limit": groups + 1}),
    );
    assert_eq!(view["not_expanded"], json!(["group:src/auth"]));
    assert_eq!(ids(&view).len(), groups);
    let view = client.ok("graph", json!({"limit": 2}));
    assert_eq!(ids(&view).len(), 2);
    assert_eq!(view["hidden"], groups - 2);
}

#[test]
fn graph_filters_and_focus() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        &[
            (
                "a/a.ts",
                "import { b } from '../b/b'; import type { T } from '../c/c'; b();",
            ),
            (
                "b/b.ts",
                "import { c } from '../c/c'; export function b() { c(); }",
            ),
            ("c/c.ts", "export function c() {} export type T = 1;"),
            ("p/p.py", "x = 1\n"),
        ],
    );
    let client = Client::open(dir.path());
    let all = client.ok("graph", json!({}));
    assert!(has_edge(&all, "group:a", "group:c") && ids(&all).contains(&"group:p"));
    let runtime = client.ok(
        "graph",
        json!({"include_type_only": false, "languages": ["typescript"]}),
    );
    assert!(!has_edge(&runtime, "group:a", "group:c"));
    assert!(!ids(&runtime).contains(&"group:p"));

    let near = client.ok("graph", json!({"focus": "c/c.ts#c"}));
    assert_eq!(ids(&near), ["c/c.ts#c", "b/b.ts#b"]);
    let far = client.ok("graph", json!({"focus": "c/c.ts#c", "depth": 2}));
    assert_eq!(ids(&far).len(), 3);
    assert!(ids(&client.ok("graph", json!({"focus": "gone"}))).is_empty());
}

#[test]
fn inspection_covers_members_of_a_class() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        &[
            (
                "a.ts",
                "export class A { one() { this.two(); } two() { helper(); } }\nfunction helper() {}",
            ),
            (
                "b.ts",
                "import { A } from './a'; export const run = () => new A().one();",
            ),
        ],
    );
    let client = Client::open(dir.path());
    let found = client.ok("inspect", json!({"id": "a.ts#A"}));
    let ends = |field: &str, end: &str| -> Vec<String> {
        let edges = found[field].as_array().unwrap();
        edges
            .iter()
            .map(|e| e[end].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(ends("outgoing", "target"), ["a.ts#helper"]);
    assert!(ends("incoming", "source").iter().all(|s| s == "b.ts#run"));
    assert_eq!(found["members"].as_array().unwrap().len(), 2);
    assert_eq!(found["ancestors"][1]["id"], "a.ts");
    let file = client.ok("inspect", json!({"id": "a.ts"}));
    assert_eq!(file["file_metrics"]["fan_in"], 1);
    assert_eq!(client.code("inspect", json!({"id": "nope"})), "not_found");

    let at = |line: u32| {
        client.ok("locate", json!({"file": "a.ts", "line": line}))["node"]["id"].clone()
    };
    assert_eq!(at(2), "a.ts#helper");
    assert_eq!(
        client.ok("locate", json!({"file": "zz.ts", "line": 1}))["node"],
        Value::Null
    );
}

#[test]
fn search_prefers_exact_names() {
    let client = Client::open(&webapp());
    let result = client.ok("search", json!({"query": "validatetoken"}));
    assert_eq!(result["hits"][0]["id"], "src/auth/token.ts#validateToken");
    let result = client.ok("search", json!({"query": "src/", "limit": 2}));
    assert_eq!(result["hits"].as_array().unwrap().len(), 2);
    assert!(result["total"].as_u64().unwrap() > 2);
}

#[test]
fn impact_reports_containers() {
    let client = Client::open(&webapp());
    let result = client.ok(
        "impact",
        json!({"target": "validateToken", "options": {"max_depth": 1}}),
    );
    let affected = result["report"]["affected"].as_array().unwrap();
    assert!(!affected.is_empty());
    for item in affected {
        assert_eq!(item["direct"], true);
        let chain = result["containers"][item["id"].as_str().unwrap()]
            .as_array()
            .unwrap();
        assert!(
            chain
                .last()
                .unwrap()
                .as_str()
                .unwrap()
                .starts_with("group:")
        );
    }
    let group = client.ok("impact", json!({"target": "group:src/auth"}));
    assert!(group["report"]["direct_count"].as_u64().unwrap() > 0);
    assert_eq!(
        client.code("impact", json!({"target": "group:none"})),
        "not_found"
    );
}

#[test]
fn source_is_limited_to_analyzed_files() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), &[("a.ts", "export {};"), (".env", "KEY=1")]);
    let client = Client::open(dir.path());
    assert_eq!(
        client.ok("source", json!({"file": "a.ts"}))["text"],
        "export {};"
    );
    assert_eq!(client.code("source", json!({"file": ".env"})), "not_found");
    let outside: Result<Request, _> =
        serde_json::from_value(json!({"method": "source", "params": {"file": "../x.ts"}}));
    assert!(outside.is_err());
}

#[cfg(unix)]
#[test]
fn source_does_not_follow_a_file_replaced_by_a_link() {
    let dir = TempDir::new().unwrap();
    let secret = TempDir::new().unwrap();
    write(secret.path(), &[("s.ts", "secret")]);
    write(dir.path(), &[("a.ts", "")]);
    let client = Client::open(dir.path());
    std::fs::remove_file(dir.path().join("a.ts")).unwrap();
    std::os::unix::fs::symlink(secret.path().join("s.ts"), dir.path().join("a.ts")).unwrap();
    assert_eq!(client.code("source", json!({"file": "a.ts"})), "read");
}

#[test]
fn preferences_apply_without_touching_the_repository() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        &[("a.ts", "import './gone';"), ("old/b.ts", "")],
    );
    let client = Client::open(dir.path());
    let overview = client.ok(
        "configure",
        json!({"exclude": ["old/**"], "disabled_diagnostics": ["unresolved_import"]}),
    );
    assert_eq!(overview["summary"]["source_files"], 1);
    let found = client.ok("diagnostics", Value::Null);
    let kinds: Vec<_> = found["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| &d["kind"])
        .collect();
    assert!(!kinds.contains(&&json!("unresolved_import")));
    assert_eq!(
        client.code("configure", json!({"exclude": ["["]})),
        "invalid_config"
    );
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn watching_publishes_updates() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), &[("a.ts", "export const a = 1;")]);
    let client = Client::open(dir.path());
    assert_eq!(
        client.ok("watch", json!({"enabled": true}))["watching"],
        true
    );
    while client.events.try_recv().is_ok() {}
    write(dir.path(), &[("b.ts", "import { a } from './a'; a;")]);
    // Reading the new file reports progress first.
    let updated = std::iter::from_fn(|| client.events.recv_timeout(Duration::from_secs(20)).ok())
        .find(|e| !matches!(e, Event::Progress { .. }));
    match updated {
        Some(Event::Updated {
            generation, added, ..
        }) => assert_eq!((generation, added), (2, 1)),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        client.ok("files", Value::Null)["files"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        client.ok("watch", json!({"enabled": false}))["watching"],
        false
    );
}

#[test]
fn watching_catches_up_with_earlier_changes() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), &[("a.ts", "export const a = 1;")]);
    let client = Client::open(dir.path());
    write(dir.path(), &[("b.ts", "export const b = 1;")]);
    while client.events.try_recv().is_ok() {}
    client.ok("watch", json!({"enabled": true}));
    let updated = std::iter::from_fn(|| client.events.recv_timeout(Duration::from_secs(20)).ok())
        .find(|e| !matches!(e, Event::Progress { .. }));
    assert!(
        matches!(updated, Some(Event::Updated { added: 1, .. })),
        "{updated:?}"
    );
}

#[test]
fn page_rejects_unsafe_nonces() {
    let client = Client::open(&webapp());
    let page = client.ok("page", json!({"nonce": "abc", "focus": "validateToken"}));
    assert!(page["html"].as_str().unwrap().contains("nonce-abc"));
    assert_eq!(
        client.code("page", json!({"nonce": "a'"})),
        "invalid_request"
    );
}

#[test]
fn stdio_answers_every_request_and_reports_bad_ones() {
    use std::sync::Mutex;
    #[derive(Clone, Default)]
    struct Buffer(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Buffer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let input = format!(
        "not json\n{}\n{}\n{}\n",
        json!({"id": 7, "method": "explode"}),
        json!({"id": 9, "method": "cancel"}),
        json!({"id": 8, "method": "open", "params": {"path": webapp()}}),
    );
    let output = Buffer::default();
    codeatlas_service::serve(input.as_bytes(), output.clone(), None).unwrap();
    let text = String::from_utf8(output.0.lock().unwrap().clone()).unwrap();
    let messages: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let answer = |id: Value| messages.iter().find(|m| m.get("id") == Some(&id)).unwrap();
    assert_eq!(answer(Value::Null)["error"]["code"], "invalid_request");
    assert_eq!(answer(json!(7))["error"]["code"], "invalid_request");
    assert_eq!(answer(json!(8))["result"]["name"], "webapp");
    assert!(messages.iter().any(|m| m["event"] == "progress"));
}
