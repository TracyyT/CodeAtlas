// Generated from the Rust protocol types by `npm run types`. Do not edit.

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
/**
 * Languages with an analysis adapter.
 */
export type Language = "typescript" | "tsx" | "javascript" | "jsx" | "python" | "rust";
export type RevisionParam =
  | {
      kind: "commit";
      name: string;
    }
  | {
      kind: "staged";
    }
  | {
      kind: "working_tree";
    };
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
export type ImpactLevel = ("file" | "symbol") | "auto";
/**
 * How a reference was connected to its target.
 *
 * Ordered from strongest to weakest so that the confidence of a path is the
 * maximum over its edges.
 */
export type Resolution = "resolved" | "inferred" | "ambiguous" | "unresolved";
/**
 * A normalized, `/`-separated path relative to the repository root.
 *
 * It doubles as the stable identifier of a file on every platform. Values
 * never contain `.`/`..` segments, a leading slash, or a drive prefix.
 */
export type RepoPath = string;

/**
 * Parameters by method name. Only its schema is used.
 */
export interface Params {
  branches: null;
  cache_info: null;
  clear_cache: null;
  configure: ConfigOverrides;
  diagnostics: null;
  diff: DiffParams;
  files: null;
  graph: GraphQuery;
  impact: ImpactParams;
  inspect: NodeParams;
  locate: LocateParams;
  metrics: null;
  open: OpenParams;
  overview: null;
  page: PageParams;
  refresh: null;
  search: SearchParams;
  source: SourceParams;
  watch: WatchParams;
}
/**
 * Personal preferences applied on top of the repository's configuration, for
 * applications that must not write into the repository.
 */
export interface ConfigOverrides {
  /**
   * Added to `diagnostics.disabled`.
   */
  disabled_diagnostics?: DiagnosticKind[];
  /**
   * Added to `analysis.exclude`.
   */
  exclude?: string[];
  /**
   * Replaces `analysis.languages` unless empty.
   */
  languages?: Language[];
}
export interface DiffParams {
  base: RevisionParam;
  head: RevisionParam;
  options?: ImpactOptions;
}
export interface ImpactOptions {
  /**
   * Follow relationships that are erased at runtime.
   */
  include_type_only?: boolean;
  /**
   * Relationship kinds to follow. Empty follows all.
   */
  kinds?: EdgeKind[];
  level?: ImpactLevel & string;
  /**
   * Maximum number of hops. `None` is unlimited.
   */
  max_depth?: number | null;
  /**
   * Weakest resolution to follow.
   */
  weakest?: Resolution & string;
}
/**
 * Selects the part of the graph to show.
 */
export interface GraphQuery {
  /**
   * Hops around `focus`.
   */
  depth?: number;
  /**
   * Groups, files, and symbols to open.
   */
  expanded?: string[];
  /**
   * Show only what is connected to this node, without containers.
   */
  focus?: string | null;
  include_type_only?: boolean;
  /**
   * Empty means all.
   */
  kinds?: EdgeKind[];
  /**
   * Empty means all.
   */
  languages?: Language[];
  /**
   * Largest number of nodes to return.
   */
  limit?: number;
  /**
   * Weakest resolution to include.
   */
  weakest?: Resolution & string;
}
export interface ImpactParams {
  options?: ImpactOptions;
  /**
   * Identifier, path, or name.
   */
  target: string;
}
export interface NodeParams {
  id: string;
}
export interface LocateParams {
  file: string;
  line: number;
}
export interface OpenParams {
  /**
   * Configuration file to use instead of `codeatlas.toml` in the root.
   */
  config?: string | null;
  overrides?: ConfigOverrides;
  path: string;
}
export interface PageParams {
  focus?: string | null;
  /**
   * Alphanumeric nonce for the script tag.
   */
  nonce: string;
}
export interface SearchParams {
  limit?: number;
  query: string;
}
export interface SourceParams {
  file: RepoPath;
}
export interface WatchParams {
  enabled: boolean;
}
