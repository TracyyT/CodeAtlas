import type { Change, EdgeKind, NodeKind, Resolution } from "@codeatlas/shared-types";

/** How a node relates to the current selection or comparison. */
export type Tone = "direct" | "indirect" | "uncertain" | "faded" | "target" | Change;

export interface GraphNode {
  id: string;
  label: string;
  /** Second line, such as the kind or the directory. */
  detail: string;
  kind: NodeKind;
  container: string | null;
  /** Number of nodes inside; 0 when there is nothing to open. */
  children: number;
  expanded: boolean;
  tone?: Tone;
  /** Says in words what the tone shows in color. */
  note?: string;
}

export interface GraphEdge {
  source: string;
  target: string;
  label: string;
  /** Inferred or ambiguous. */
  uncertain: boolean;
  tone?: "faded" | "added" | "removed";
}

export const edgeId = (edge: Pick<GraphEdge, "source" | "target">) => `${edge.source}\n${edge.target}`;

const VERBS: Record<EdgeKind, string> = {
  imports: "imports",
  re_exports: "re-exports",
  dynamic_import: "imports dynamically",
  declares_module: "declares module",
  calls: "calls",
  instantiates: "instantiates",
  extends: "extends",
  implements: "implements",
  renders: "renders",
  uses_type: "uses type",
  references: "references",
};

export const EDGE_KINDS = Object.keys(VERBS) as EdgeKind[];

export const verb = (kind: EdgeKind) => VERBS[kind];

export const isUncertain = (resolution: Resolution) => resolution !== "resolved";

export function kindLabel(kind: NodeKind): string {
  if (kind === "group") return "directory";
  return kind === "type_alias" ? "type" : kind;
}

/** Splits an identifier into the part to emphasize and its context. */
export function describe(id: string): { name: string; context: string } {
  if (id.startsWith("group:")) return { name: id.slice(6), context: "" };
  const hash = id.indexOf("#");
  if (hash >= 0) return { name: id.slice(hash + 1), context: id.slice(0, hash) };
  const slash = id.lastIndexOf("/");
  return { name: id.slice(slash + 1), context: id.slice(0, Math.max(slash, 0)) };
}
