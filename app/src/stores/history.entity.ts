import { makeAutoObservable } from "mobx";

export type Msg = { role: "user" | "assistant"; content: string };

/** Committed conversation turns. Persistence happens in usecases; this
 *  entity is pure data. `recent` is what the model sees (context window). */
export class HistoryEntity {
  turns: Msg[] = [];

  constructor() {
    makeAutoObservable(this, {}, { autoBind: true });
  }

  get recent(): Msg[] {
    return this.turns.slice(-8);
  }

  get count(): number {
    return this.turns.length;
  }

  setTurns(turns: Msg[]): void {
    this.turns = turns;
  }

  commit(user: string | undefined, assistant: string | undefined): void {
    if (user) this.turns.push({ role: "user", content: user });
    if (assistant) this.turns.push({ role: "assistant", content: assistant });
  }

  reset(): void {
    this.turns = [];
  }
}

export const historyStore = new HistoryEntity();
