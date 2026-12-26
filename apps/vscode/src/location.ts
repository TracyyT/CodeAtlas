import type { Location } from "@codeatlas/shared-types";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { Position, Range, Uri } from "vscode";

/** Converts a one-based UTF-8 column to a zero-based UTF-16 one. */
export function toCharacter(line: string, column: number): number {
  return Buffer.from(line).subarray(0, column - 1).toString().length;
}

/**
 * Turns locations of the engine into editor ranges in the analyzed folder.
 * Create one per batch: it keeps the files it has read.
 */
export class Locations {
  readonly #folder: string;
  readonly #lines = new Map<string, string[]>();

  constructor(folder: string) {
    this.#folder = folder;
  }

  uri(file: string): Uri {
    return Uri.file(join(this.#folder, ...file.split("/")));
  }

  range({ file, range }: Location): Range {
    const point = ({ line, column }: { line: number; column: number }) =>
      new Position(line - 1, toCharacter(this.#text(file)[line - 1] ?? "", column));
    return new Range(point(range.start), point(range.end));
  }

  #text(file: string): string[] {
    let lines = this.#lines.get(file);
    if (!lines) {
      try {
        lines = readFileSync(this.uri(file).fsPath, "utf8").split(/\r?\n/);
      } catch {
        lines = []; // Deleted since the analysis.
      }
      this.#lines.set(file, lines);
    }
    return lines;
  }
}
