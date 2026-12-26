// Generated from the Rust protocol types by `npm run types`. Do not edit.

/**
 * A normalized, `/`-separated path relative to the repository root.
 *
 * It doubles as the stable identifier of a file on every platform. Values
 * never contain `.`/`..` segments, a leading slash, or a drive prefix.
 */
export type RepoPath = string;
/**
 * Languages with an analysis adapter.
 */
export type Language = "typescript" | "tsx" | "javascript" | "jsx" | "python" | "rust";
export type DiagnosticKind =
  | "forbidden_dependency"
  | "circular_dependency"
  | "unresolved_import"
  | "syntax_error"
  | "high_coupling"
  | "high_complexity"
  | "long_function"
  | "deep_nesting"
  | "too_many_parameters"
  | "unused_export"
  | "unreachable_module";
export type Severity = "info" | "warning" | "error";
export type EdgeKind =
  | (
      | "imports"
      | "re_exports"
      | "dynamic_import"
      | "calls"
      | "instantiates"
      | "extends"
      | "implements"
      | "renders"
      | "uses_type"
      | "references"
    )
  | "declares_module";
/**
 * How a reference was connected to its target.
 *
 * Ordered from strongest to weakest so that the confidence of a path is the
 * maximum over its edges.
 */
export type Resolution = "resolved" | "inferred" | "ambiguous" | "unresolved";
export type Change = "added" | "removed" | "modified";
export type FileStatus = "added" | "deleted" | "modified" | "renamed";
export type NodeKind = ("group" | "file") | SymbolKind;
export type SymbolKind =
  | "function"
  | "method"
  | "class"
  | "struct"
  | "interface"
  | "trait"
  | "enum"
  | "type_alias"
  | "module"
  | "constant"
  | "variable";
export type Event =
  | {
      done: number;
      event: "progress";
      total: number;
    }
  | {
      added: number;
      duration_ms: number;
      event: "updated";
      generation: number;
      modified: number;
      removed: number;
    }
  | {
      event: "update_failed";
      message: string;
    };
export type Visibility = ("public" | "protected" | "private") | "internal";
export type ImpactLevel = ("file" | "symbol") | "auto";
export type UnresolvedKind = "import" | ReferenceKind;
export type ReferenceKind =
  ("calls" | "instantiates" | "extends" | "implements" | "uses_type") | "renders" | "references";
export type UnresolvedReason =
  | "external"
  | "not_analyzed"
  | "missing_module"
  | "missing_name"
  | "dynamic_specifier"
  | "unknown_name"
  | "unknown_receiver"
  | "unknown_member";

/**
 * Results by method name. Only its schema is used.
 */
export interface Results {
  branches: Branches;
  cache_info: CacheDetails;
  clear_cache: CacheDetails;
  configure: Overview;
  diagnostics: DiagnosticList;
  diff: DiffReport;
  /**
   * Sent without a request.
   */
  event: Event;
  files: FileList;
  graph: GraphView;
  impact: ImpactResult;
  inspect: Inspection;
  locate: Located;
  metrics: Metrics;
  open: Overview;
  overview: Overview;
  page: Page;
  refresh: Overview;
  search: SearchResult;
  source: Source;
  watch: Overview;
}
export interface Branches {
  names: string[];
}
export interface CacheDetails {
  bytes: number | null;
  /**
   * Absent when caching is disabled.
   */
  path: string | null;
}
export interface Overview {
  /**
   * Milliseconds since the Unix epoch.
   */
  analyzed_at: number;
  cached_files: number;
  config_file: string | null;
  duration_ms: number;
  /**
   * Increases whenever the analysis changes.
   */
  generation: number;
  has_git: boolean;
  most_complex: FunctionRow[];
  most_connected: FileMetrics[];
  name: string;
  parsed_files: number;
  root: string;
  summary: Summary;
  watching: boolean;
}
export interface FunctionRow {
  id: string;
  location: Location;
  metrics: FunctionMetrics;
  name: string;
}
export interface Location {
  file: RepoPath;
  range: SourceRange;
}
/**
 * Half-open range: `end` is the position just past the last character.
 */
export interface SourceRange {
  end: Position;
  start: Position;
}
/**
 * One-based line and one-based UTF-8 byte column.
 */
export interface Position {
  column: number;
  line: number;
}
/**
 * Size and branching measurements for a callable. Rules are documented in
 * `docs/metrics.md`.
 */
export interface FunctionMetrics {
  cyclomatic: number;
  lines: number;
  max_nesting: number;
  parameters: number;
}
/**
 * Position of a file in the dependency graph.
 */
export interface FileMetrics {
  /**
   * Dependencies on files in another directory.
   */
  cross_directory: number;
  /**
   * Longest chain of dependencies below this file.
   */
  depth: number;
  /**
   * Distinct files that depend on this one.
   */
  fan_in: number;
  /**
   * Distinct files this one depends on.
   */
  fan_out: number;
  file: RepoPath;
  group: string;
  /**
   * Import and export statements elsewhere that name this file.
   */
  incoming: number;
  /**
   * `fan_out / (fan_in + fan_out)`: 0 is depended upon, 1 only depends.
   */
  instability: number;
  /**
   * Neither depends on nor is used by another file.
   */
  isolated: boolean;
  lines: number;
  /**
   * Import and export statements in this file that name repository files.
   */
  outgoing: number;
  symbols: number;
}
export interface Summary {
  /**
   * Lines that are not blank. Comments are included.
   */
  code_lines: number;
  cycles: number;
  diagnostics: {
    error?: number;
    info?: number;
    warning?: number;
  };
  file_dependencies: number;
  files_with_syntax_errors: number;
  languages: LanguageStats[];
  lines: number;
  /**
   * Symbol relationships by resolution.
   */
  resolutions: {
    [k: string]: number | undefined;
  };
  skipped_files: number;
  source_files: number;
  symbol_dependencies: number;
  symbols: number;
  total_bytes: number;
  /**
   * Every regular file that is not ignored or excluded.
   */
  total_files: number;
  /**
   * References by the reason they could not be resolved.
   */
  unresolved: {
    [k: string]: number | undefined;
  };
}
export interface LanguageStats {
  code_lines: number;
  files: number;
  label: string;
  language: Language;
}
export interface DiagnosticList {
  diagnostics: Diagnostic[];
}
export interface Diagnostic {
  kind: DiagnosticKind;
  location: Location;
  message: string;
  /**
   * Graph nodes the finding is about.
   */
  nodes: string[];
  related?: RelatedLocation[];
  severity: Severity;
}
export interface RelatedLocation {
  location: Location;
  message: string;
}
export interface DiffReport {
  base: string;
  cycles: CycleChange;
  /**
   * Changed relationships between files.
   */
  dependencies: DependencyChange[];
  files: FileChange[];
  head: string;
  impact: DiffImpact;
  /**
   * Architecture rule violations that the older state did not have.
   */
  new_violations: Diagnostic[];
  symbols: SymbolChange[];
}
export interface CycleChange {
  introduced: Cycle[];
  resolved: Cycle[];
}
/**
 * A strongly connected component with more than one node.
 */
export interface Cycle {
  members: string[];
  /**
   * A shortest closed walk through the group. The target of the last edge
   * is the source of the first.
   */
  path: Edge[];
}
/**
 * A relationship pointing from the dependent to its dependency.
 */
export interface Edge {
  /**
   * Why the target was chosen, present unless the link is direct.
   */
  explanation?: string | null;
  kind: EdgeKind;
  /**
   * First place in the source that creates the relationship.
   */
  location: Location;
  /**
   * Number of places that create the same relationship.
   */
  occurrences: number;
  resolution: Resolution;
  source: string;
  target: string;
  /**
   * Erased at runtime, such as `import type`.
   */
  type_only: boolean;
}
export interface DependencyChange {
  change: Change;
  kind: EdgeKind;
  location: Location;
  source: string;
  target: string;
}
export interface FileChange {
  /**
   * Code outside of any symbol changed, including import statements.
   */
  module_code_changed: boolean;
  path: RepoPath;
  previous_path?: RepoPath | null;
  status: FileStatus;
}
export interface DiffImpact {
  /**
   * Dependents of added and modified code in the newer state, and of
   * removed code in the older one. Changed components are not repeated.
   */
  affected: Affected[];
  direct_count: number;
  groups: ImpactGroup[];
  indirect_count: number;
}
/**
 * A component that depends on a target, directly or through others.
 */
export interface Affected {
  /**
   * Weakest resolution along the path.
   */
  confidence: Resolution;
  direct: boolean;
  /**
   * Hops to the nearest target; 1 is a direct dependent.
   */
  distance: number;
  explanation: string;
  group: string;
  id: string;
  kind: NodeKind;
  label: string;
  location?: Location | null;
  /**
   * Shortest dependency path, from this component to the target.
   */
  path: string[];
  /**
   * First relationship on that path.
   */
  via: Edge;
}
export interface ImpactGroup {
  direct: number;
  indirect: number;
  name: string;
}
export interface SymbolChange {
  change: Change;
  exported: boolean;
  id: string;
  kind: SymbolKind;
  /**
   * In the newer state, or the older one for removed symbols.
   */
  location: Location;
  name: string;
  signature_changed: boolean;
}
export interface FileList {
  files: FileRow[];
  skipped: SkippedRecord[];
}
export interface FileRow {
  language: Language;
  path: RepoPath;
  symbols: number;
  syntax_errors: number;
}
export interface SkippedRecord {
  path: string;
  reason: string;
}
export interface GraphView {
  edges: ViewEdge[];
  /**
   * Nodes left out because of the limit.
   */
  hidden: number;
  nodes: ViewNode[];
  /**
   * Requested expansions that would exceed the limit.
   */
  not_expanded: string[];
}
/**
 * One or more relationships between two visible nodes.
 */
export interface ViewEdge {
  count: number;
  kinds: EdgeKind[];
  /**
   * Strongest resolution among the relationships.
   */
  resolution: Resolution;
  source: string;
  target: string;
  type_only: boolean;
}
export interface ViewNode {
  /**
   * Number of nodes that opening this one reveals.
   */
  children: number;
  /**
   * Open node that this one is drawn inside of.
   */
  container: string | null;
  doc?: string | null;
  expanded: boolean;
  exported: boolean;
  id: string;
  kind: NodeKind;
  label: string;
  language?: Language | null;
  /**
   * Absent for groups.
   */
  location?: Location | null;
  metrics?: FunctionMetrics | null;
  /**
   * Enclosing symbol, file, or group.
   */
  parent?: string | null;
  signature?: string | null;
  /**
   * Number of files or symbols the node stands for.
   */
  size: number;
  visibility?: Visibility | null;
}
export interface ImpactResult {
  /**
   * Enclosing nodes of each target and affected component, innermost
   * first, to place results in a view that shows only containers.
   */
  containers: {
    [k: string]: string[] | undefined;
  };
  report: ImpactReport;
}
/**
 * Components that may be affected by a change. This is a statement about
 * static dependencies, not a prediction of runtime failure.
 */
export interface ImpactReport {
  /**
   * Nearest first.
   */
  affected: Affected[];
  direct_count: number;
  groups: ImpactGroup[];
  indirect_count: number;
  level: ImpactLevel;
  max_depth: number | null;
  targets: ImpactTarget[];
}
export interface ImpactTarget {
  id: string;
  kind: NodeKind;
  label: string;
  location?: Location | null;
}
export interface Inspection {
  /**
   * Enclosing nodes, outermost first.
   */
  ancestors: Hit[];
  file_metrics: FileMetrics | null;
  /**
   * Relationships that cross the boundary of the node.
   */
  incoming: Edge[];
  members: Hit[];
  node: Node;
  outgoing: Edge[];
  unresolved: Unresolved[];
}
export interface Hit {
  id: string;
  kind: NodeKind;
  label: string;
  location: Location | null;
}
export interface Node {
  doc?: string | null;
  exported: boolean;
  id: string;
  kind: NodeKind;
  label: string;
  language?: Language | null;
  /**
   * Absent for groups.
   */
  location?: Location | null;
  metrics?: FunctionMetrics | null;
  /**
   * Enclosing symbol, file, or group.
   */
  parent?: string | null;
  signature?: string | null;
  /**
   * Number of files or symbols the node stands for.
   */
  size: number;
  visibility?: Visibility | null;
}
/**
 * A reference that could not be connected to a declaration.
 */
export interface Unresolved {
  detail?: string | null;
  kind: UnresolvedKind;
  location: Location;
  name: string;
  reason: UnresolvedReason;
  source: string;
}
export interface Located {
  /**
   * Innermost symbol at the position, or the file.
   */
  node: Hit | null;
}
export interface Metrics {
  files: FileMetrics[];
  functions: FunctionRow[];
}
export interface Page {
  html: string;
}
export interface SearchResult {
  hits: Hit[];
  /**
   * Matches found, including those beyond the limit.
   */
  total: number;
}
export interface Source {
  file: RepoPath;
  language: Language;
  text: string;
}
