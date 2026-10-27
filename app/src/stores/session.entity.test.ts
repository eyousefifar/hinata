import { describe, expect, test } from "bun:test";
import { SessionEntity } from "./session.entity";

describe("SessionEntity", () => {
  test("finalizeTurn returns what was said and clears the live block", () => {
    const s = new SessionEntity();
    s.setTranscript("hello hinata");
    s.appendReply("hi there");
    const turn = s.finalizeTurn();
    expect(turn.user).toBe("hello hinata");
    expect(turn.assistant).toBe("hi there");
    expect(s.transcript).toBe("");
    expect(s.reply).toBe("");
    expect(s.turnActive).toBe(false);
  });

  test("finalizeTurn skips empty sides", () => {
    const s = new SessionEntity();
    s.setTranscript("only a question");
    const turn = s.finalizeTurn();
    expect(turn.user).toBe("only a question");
    expect(turn.assistant).toBeUndefined();
  });

  test("bumpSession invalidates the previous generation", () => {
    const s = new SessionEntity();
    const gen = s.sessionId;
    s.bumpSession();
    expect(s.sessionId).toBe(gen + 1);
  });

  test("setTiming is first-write-wins", () => {
    const s = new SessionEntity();
    s.setTiming("sttMs", 100);
    s.setTiming("sttMs", 999);
    expect(s.timings.sttMs).toBe(100);
  });
});
