import { audit } from "./audit";

/** Trims and uppercases a label. */
export function format(value: string): string {
  audit("format");
  return value.trim().toUpperCase();
}
