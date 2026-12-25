import * as auth from "../auth";
import { missingHelper } from "../util/format";
import { audit } from "../util/audit";
import { gone } from "./not-there";

interface App {
  get(path: string, handler: (token: string) => unknown): void;
}

export function adminPanel(token: string): boolean {
  missingHelper();
  gone();
  audit("admin");
  return auth.validateToken(token) !== null;
}

export function registerAdmin(app: App): void {
  app.get("/admin", adminPanel);
}
