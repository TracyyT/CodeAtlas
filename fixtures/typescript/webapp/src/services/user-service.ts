import { validateToken } from "@auth";
import { Account } from "@/domain/user";
import { format } from "../util/format";

export class UserService {
  constructor(private readonly prefix: string) {}

  currentUser(token: string): string | null {
    const payload = validateToken(token);
    if (!payload) {
      return null;
    }
    const account = new Account(payload.user.id);
    return this.prefix + format(account.summary());
  }
}
