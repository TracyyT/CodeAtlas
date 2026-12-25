import { UserStore } from "../infrastructure/user-store";

export interface User {
  id: string;
  name: string;
}

export abstract class Entity {
  constructor(readonly id: string) {}
  describe(): string {
    return `entity ${this.id}`;
  }
}

export class Account extends Entity {
  private store = new UserStore();

  load(): User | undefined {
    return this.store.find(this.id);
  }

  summary(): string {
    return this.describe();
  }
}
