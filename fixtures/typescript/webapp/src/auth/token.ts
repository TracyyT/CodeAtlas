import type { User } from "../domain/user";

const SECRET_LENGTH = 32;

export interface TokenPayload {
  user: User;
  expiresAt: number;
}

/** Checks a token and returns its payload, or null when it is not valid. */
export function validateToken(token: string): TokenPayload | null {
  if (token.length < SECRET_LENGTH) {
    return null;
  }
  const payload = decode(token);
  return payload && payload.expiresAt > Date.now() ? payload : null;
}

function decode(token: string): TokenPayload | null {
  try {
    return JSON.parse(token) as TokenPayload;
  } catch {
    return null;
  }
}
