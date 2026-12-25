#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use codeatlas_analysis::{ImpactLevel, ImpactOptions, ImpactReport, SelectError};
use codeatlas_core::Resolution;
use codeatlas_graph::EdgeKind;
use support::{analyze, fixture, open};

fn list(report: &ImpactReport) -> Vec<String> {
    report
        .affected
        .iter()
        .map(|a| format!("{} {}", a.distance, a.id))
        .collect()
}

#[test]
fn symbol_impact_separates_direct_and_indirect() {
    let project = open(&fixture("typescript/webapp"));
    let analysis = project.analysis();
    let target = analysis.select("validateToken").unwrap().id;
    let report = analysis.impact(&[target], &ImpactOptions::default());
    assert_eq!(
        list(&report),
        [
            "1 src/auth/middleware.ts#authMiddleware",
            "1 src/routes/admin.ts#adminPanel",
            "1 src/services/user-service.ts#UserService.currentUser",
            "2 src/auth/index.ts",
            "2 src/routes/admin.ts#registerAdmin",
            "2 src/routes/dashboard.ts#dashboardRoutes.home",
            "3 src/main.ts",
            "3 src/routes/dashboard.ts#registerDashboard",
        ]
    );
    assert_eq!((report.direct_count, report.indirect_count), (3, 5));

    let register = &report.affected[7];
    assert_eq!(
        register.explanation,
        "`registerDashboard` references `dashboardRoutes.home`, which calls `authMiddleware`, which calls `validateToken`"
    );
    assert_eq!(register.path.len(), 4);
    assert_eq!(
        &*register.via.target,
        "src/routes/dashboard.ts#dashboardRoutes.home"
    );
    assert_eq!(report.groups[0].name, "src/routes");
    assert_eq!((report.groups[0].direct, report.groups[0].indirect), (1, 3));
}

#[test]
fn file_impact_and_depth_limit() {
    let project = open(&fixture("typescript/webapp"));
    let analysis = project.analysis();
    let target = analysis.select("./src/auth/token.ts").unwrap().id;
    let mut options = ImpactOptions {
        max_depth: Some(1),
        ..ImpactOptions::default()
    };
    let report = analysis.impact(std::slice::from_ref(&target), &options);
    assert_eq!(report.level, ImpactLevel::File);
    assert_eq!(
        list(&report),
        ["1 src/auth/index.ts", "1 src/auth/middleware.ts"]
    );

    options.max_depth = Some(0);
    assert!(
        analysis
            .impact(std::slice::from_ref(&target), &options)
            .affected
            .is_empty()
    );

    options.max_depth = None;
    let all = analysis.impact(&[target], &options);
    assert!(
        list(&all).contains(&"4 src/main.ts".to_owned())
            || list(&all).contains(&"3 src/main.ts".to_owned())
    );
}

#[test]
fn filters_restrict_what_is_followed() {
    let project = open(&fixture("typescript/webapp"));
    let analysis = project.analysis();
    let target = analysis.select("UserService.currentUser").unwrap().id;
    let targets = [target];
    let all = analysis.impact(&targets, &ImpactOptions::default());
    assert_eq!(all.affected[0].confidence, Resolution::Inferred);
    // Uncertainty carries over to everything further along the path.
    assert!(
        all.affected
            .iter()
            .all(|a| a.confidence == Resolution::Inferred)
    );

    let strict = ImpactOptions {
        weakest: Resolution::Resolved,
        ..ImpactOptions::default()
    };
    assert!(analysis.impact(&targets, &strict).affected.is_empty());

    let user = [analysis.select("User").unwrap().id];
    let runtime_only = ImpactOptions {
        include_type_only: false,
        ..ImpactOptions::default()
    };
    assert!(
        !analysis
            .impact(&user, &ImpactOptions::default())
            .affected
            .is_empty()
    );
    assert!(analysis.impact(&user, &runtime_only).affected.is_empty());

    let calls = ImpactOptions {
        kinds: vec![EdgeKind::Extends],
        ..ImpactOptions::default()
    };
    let entity = [analysis.select("Entity").unwrap().id];
    let report = analysis.impact(&entity, &calls);
    assert_eq!(list(&report), ["1 src/domain/user.ts#Account"]);
}

#[test]
fn cyclic_code_terminates_and_classes_include_members() {
    let analysis = analyze(&[
        (
            "a.ts",
            "import {b} from './b'; export function a() { b(); }",
        ),
        (
            "b.ts",
            "import {a} from './a'; export function b() { a(); }",
        ),
        ("c.ts", "export class C { m() {} }"),
        (
            "d.ts",
            "import {C} from './c'; export function d(c: C) { c.m(); }",
        ),
    ]);
    let a = analysis.select("a").unwrap().id;
    assert_eq!(
        list(&analysis.impact(&[a], &ImpactOptions::default())),
        ["1 b.ts#b"]
    );
    let c = analysis.select("C").unwrap().id;
    assert_eq!(
        list(&analysis.impact(&[c], &ImpactOptions::default())),
        ["1 d.ts#d"]
    );
}

#[test]
fn selection_never_guesses() {
    let analysis = analyze(&[
        ("a.ts", "export function run() {} class Job { stop() {} }"),
        ("b.ts", "export function run() {}"),
    ]);
    let error = analysis.select("run").unwrap_err();
    assert_eq!(
        error,
        SelectError::Ambiguous {
            name: "run".into(),
            candidates: vec!["a.ts#run".into(), "b.ts#run".into()],
        }
    );
    assert_eq!(
        &*analysis.select_symbol("run", Some("b.ts")).unwrap().id,
        "b.ts#run"
    );
    assert_eq!(&*analysis.select("stop()").unwrap().id, "a.ts#Job.stop");
    assert_eq!(&*analysis.select("a.ts#Job").unwrap().id, "a.ts#Job");
    assert!(matches!(
        analysis.select("zzz.ts"),
        Err(SelectError::NoFile(_))
    ));
    let error = analysis.select("sto").unwrap_err().to_string();
    assert!(error.contains("Job.stop"), "{error}");
}
