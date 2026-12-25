// Shares its name with the function in util, but is unrelated to it.
function format(rows: number[]): string {
  return rows.join(",");
}

export function buildReport(): string {
  return format([1, 2, 3]);
}
