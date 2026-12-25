import type { User } from "../domain/user";

export class UserStore {
  private users = new Map<string, User>();

  find(id: string): User | undefined {
    return this.users.get(id);
  }
}
