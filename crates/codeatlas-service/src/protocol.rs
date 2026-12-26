//! Requests, results, and events. `docs/protocol.md` describes the exchange.

use codeatlas_analysis::{
    ConfigOverrides, Diagnostic, DiffReport, FileMetrics, FunctionRow, ImpactOptions, ImpactReport,
    Revision, SkippedRecord, Summary,
};
use codeatlas_core::{Language, RepoPath, Resolution};
use codeatlas_graph::{Edge, EdgeKind, Location, Node, NodeId, NodeKind, Unresolved};
use schemars::generate::SchemaSettings;
use schemars::{JsonSchema, Schema};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Request {
    Open(OpenParams),
    Refresh,
    Configure(ConfigOverrides),
    Watch(WatchParams),
    Overview,
    Files,
    Search(SearchParams),
    Graph(GraphQuery),
    Inspect(NodeParams),
    Locate(LocateParams),
    Source(SourceParams),
    Impact(ImpactParams),
    Diagnostics,
    Metrics,
    Branches,
    Diff(DiffParams),
    Page(PageParams),
    CacheInfo,
    ClearCache,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenParams {
    pub path: PathBuf,
    /// Configuration file to use instead of `codeatlas.toml` in the root.
    #[serde(default)]
    pub config: Option<PathBuf>,
    #[serde(default)]
    pub overrides: ConfigOverrides,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WatchParams {
    pub enabled: bool,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchParams {
    pub query: String,
    #[serde(default = "default_search_limit")]
    pub limit: usize,
}

fn default_search_limit() -> usize {
    50
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NodeParams {
    pub id: NodeId,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LocateParams {
    pub file: String,
    pub line: u32,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceParams {
    pub file: RepoPath,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImpactParams {
    /// Identifier, path, or name.
    pub target: String,
    #[serde(default)]
    pub options: ImpactOptions,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DiffParams {
    pub base: RevisionParam,
    pub head: RevisionParam,
    #[serde(default)]
    pub options: ImpactOptions,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RevisionParam {
    Commit { name: String },
    Staged,
    WorkingTree,
}

impl From<RevisionParam> for Revision {
    fn from(value: RevisionParam) -> Self {
        match value {
            RevisionParam::Commit { name } => Revision::Commit(name),
            RevisionParam::Staged => Revision::Staged,
            RevisionParam::WorkingTree => Revision::WorkingTree,
        }
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PageParams {
    /// Alphanumeric nonce for the script tag.
    pub nonce: String,
    #[serde(default)]
    pub focus: Option<String>,
}

/// Selects the part of the graph to show.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct GraphQuery {
    /// Groups, files, and symbols to open.
    pub expanded: Vec<NodeId>,
    /// Show only what is connected to this node, without containers.
    pub focus: Option<NodeId>,
    /// Hops around `focus`.
    pub depth: usize,
    /// Empty means all.
    pub languages: Vec<Language>,
    /// Empty means all.
    pub kinds: Vec<EdgeKind>,
    /// Weakest resolution to include.
    pub weakest: Resolution,
    pub include_type_only: bool,
    /// Largest number of nodes to return.
    pub limit: usize,
}

impl Default for GraphQuery {
    fn default() -> Self {
        Self {
            expanded: Vec::new(),
            focus: None,
            depth: 1,
            languages: Vec::new(),
            kinds: Vec::new(),
            weakest: Resolution::Ambiguous,
            include_type_only: true,
            limit: 300,
        }
    }
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ViewNode {
    #[serde(flatten)]
    pub node: Node,
    /// Number of nodes that opening this one reveals.
    pub children: usize,
    pub expanded: bool,
    /// Open node that this one is drawn inside of.
    pub container: Option<NodeId>,
}

/// One or more relationships between two visible nodes.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ViewEdge {
    pub source: NodeId,
    pub target: NodeId,
    pub kinds: Vec<EdgeKind>,
    /// Strongest resolution among the relationships.
    pub resolution: Resolution,
    pub count: u32,
    pub type_only: bool,
}

#[derive(Debug, Clone, Default, Serialize, JsonSchema)]
pub struct GraphView {
    pub nodes: Vec<ViewNode>,
    pub edges: Vec<ViewEdge>,
    /// Requested expansions that would exceed the limit.
    pub not_expanded: Vec<NodeId>,
    /// Nodes left out because of the limit.
    pub hidden: usize,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Overview {
    pub name: String,
    pub root: String,
    pub summary: Summary,
    /// Increases whenever the analysis changes.
    pub generation: u64,
    /// Milliseconds since the Unix epoch.
    pub analyzed_at: u64,
    pub duration_ms: f64,
    pub parsed_files: usize,
    pub cached_files: usize,
    pub watching: bool,
    pub has_git: bool,
    pub config_file: Option<String>,
    pub most_connected: Vec<FileMetrics>,
    pub most_complex: Vec<FunctionRow>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct FileRow {
    pub path: RepoPath,
    pub language: Language,
    pub symbols: usize,
    pub syntax_errors: usize,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct FileList {
    pub files: Vec<FileRow>,
    pub skipped: Vec<SkippedRecord>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Hit {
    pub id: NodeId,
    pub label: String,
    pub kind: NodeKind,
    pub location: Option<Location>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct SearchResult {
    pub hits: Vec<Hit>,
    /// Matches found, including those beyond the limit.
    pub total: usize,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Inspection {
    pub node: Node,
    /// Enclosing nodes, outermost first.
    pub ancestors: Vec<Hit>,
    pub members: Vec<Hit>,
    /// Relationships that cross the boundary of the node.
    pub incoming: Vec<Edge>,
    pub outgoing: Vec<Edge>,
    pub unresolved: Vec<Unresolved>,
    pub file_metrics: Option<FileMetrics>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Located {
    /// Innermost symbol at the position, or the file.
    pub node: Option<Hit>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Source {
    pub file: RepoPath,
    pub language: Language,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ImpactResult {
    pub report: ImpactReport,
    /// Enclosing nodes of each target and affected component, innermost
    /// first, to place results in a view that shows only containers.
    pub containers: BTreeMap<NodeId, Vec<NodeId>>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DiagnosticList {
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Metrics {
    pub files: Vec<FileMetrics>,
    pub functions: Vec<FunctionRow>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Branches {
    pub names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Page {
    pub html: String,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct CacheDetails {
    /// Absent when caching is disabled.
    pub path: Option<String>,
    pub bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    Progress {
        done: usize,
        total: usize,
    },
    /// The working tree changed and the analysis was brought up to date.
    Updated {
        generation: u64,
        added: usize,
        modified: usize,
        removed: usize,
        duration_ms: f64,
    },
    /// A change could not be analyzed. The previous results remain.
    UpdateFailed {
        message: String,
    },
}

/// Parameters by method name. Only its schema is used.
#[derive(JsonSchema)]
#[allow(dead_code)]
struct Params {
    open: OpenParams,
    refresh: (),
    configure: ConfigOverrides,
    watch: WatchParams,
    overview: (),
    files: (),
    search: SearchParams,
    graph: GraphQuery,
    inspect: NodeParams,
    locate: LocateParams,
    source: SourceParams,
    impact: ImpactParams,
    diagnostics: (),
    metrics: (),
    branches: (),
    diff: DiffParams,
    page: PageParams,
    cache_info: (),
    clear_cache: (),
}

/// Results by method name. Only its schema is used.
#[derive(JsonSchema)]
#[allow(dead_code)]
struct Results {
    open: Overview,
    refresh: Overview,
    configure: Overview,
    watch: Overview,
    overview: Overview,
    files: FileList,
    search: SearchResult,
    graph: GraphView,
    inspect: Inspection,
    locate: Located,
    source: Source,
    impact: ImpactResult,
    diagnostics: DiagnosticList,
    metrics: Metrics,
    branches: Branches,
    diff: DiffReport,
    page: Page,
    cache_info: CacheDetails,
    clear_cache: CacheDetails,
    /// Sent without a request.
    event: Event,
}

#[derive(Serialize)]
pub struct ProtocolSchema {
    params: Schema,
    results: Schema,
}

/// Parameters are described as the service reads them, with defaults being
/// optional, and results as it writes them.
pub fn schema() -> ProtocolSchema {
    ProtocolSchema {
        params: SchemaSettings::draft07()
            .into_generator()
            .into_root_schema_for::<Params>(),
        results: SchemaSettings::draft07()
            .for_serialize()
            .into_generator()
            .into_root_schema_for::<Results>(),
    }
}
