import { describe, expect, test } from "bun:test";
import { HistoryEntity } from "./history.entity";

describe("HistoryEntity", () => {
  test("commit pushes both roles and skips missing sides", () => {
    const h = new HistoryEntity();
    h.commit("q", "a");
    h.commit(undefined, "a2");
    expect(h.turns).toEqual([
      { role: "user", content: "q" },
      { role: "assistant", content: "a" },
      { role: "assistant", content: "a2" },
    ]);
  });

  test("recent is the last eight turns", () => {
    const h = new HistoryEntity();
    for (let i = 0; i < 12; i++) h.commit(`q${i}`, `a${i}`);
    expect(h.recent.length).toBe(8);
    expect(h.recent[0].content).toBe("q8");
  });

  test("reset clears", () => {
    const h = new HistoryEntity();
    h.commit("q", "a");
    h.reset();
    expect(h.count).toBe(0);
  });
});
