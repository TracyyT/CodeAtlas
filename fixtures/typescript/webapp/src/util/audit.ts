import { format } from "./format";

export function audit(event: string): void {
  if (event !== "format") {
    console.log(format(event));
  }
}

export function unusedExport(): number {
  return 1;
}
