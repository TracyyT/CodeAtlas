import { validateToken as check } from "./token";

export type Next = () => void;

export function authMiddleware(token: string, next: Next): void {
  if (check(token)) {
    next();
  }
}
