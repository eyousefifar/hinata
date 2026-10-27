import { describe, expect, test } from "bun:test";
import { TtsQueueEntity } from "./tts.entity";

const fakeAudio = (): HTMLAudioElement =>
  ({ pause: () => {}, src: "" }) as unknown as HTMLAudioElement;

describe("TtsQueueEntity", () => {
  test("pending is FIFO and drained flips false while busy", () => {
    const t = new TtsQueueEntity();
    t.enqueueSentence("one");
    t.enqueueSentence("two");
    expect(t.takePending()).toBe("one");
    expect(t.takePending()).toBe("two");
    expect(t.takePending()).toBeUndefined();
    expect(t.drained).toBe(true);
    t.enqueueSentence("three");
    expect(t.drained).toBe(false);
  });

  test("stopAll silences current, ready and pending", () => {
    const t = new TtsQueueEntity();
    const a = fakeAudio();
    let paused = false;
    (a as any).pause = () => { paused = true; };
    t.beginPlaying(a);
    t.pushReady(fakeAudio());
    t.enqueueSentence("queued");
    t.setSynthBusy(true);
    t.stopAll();
    expect(paused).toBe(true);
    expect(t.ready.length).toBe(0);
    expect(t.pending.length).toBe(0);
    expect(t.drained).toBe(true);
  });

  test("finishPlaying removes the element", () => {
    const t = new TtsQueueEntity();
    const a = fakeAudio();
    t.pushReady(a);
    t.takeReady();
    t.beginPlaying(a);
    t.finishPlaying(a);
    expect(t.ready.length).toBe(0);
    expect(t.current).toBeNull();
  });

  test("stopAll revokes blob-backed audio", () => {
    let revoked: string | null = null;
    const realRevoke = URL.revokeObjectURL;
    URL.revokeObjectURL = (u: string) => { revoked = u; };
    try {
      const t = new TtsQueueEntity();
      const a = fakeAudio();
      (a as any).src = "blob:hinata-audio";
      let paused = false;
      (a as any).pause = () => { paused = true; };
      t.beginPlaying(a);
      // MobX wraps stored plain objects — assert through the store's view.
      const seen = t.current!;
      t.stopAll();
      expect(paused).toBe(true);
      expect(revoked).toBe("blob:hinata-audio");
      expect(seen.src).toBe("");
    } finally {
      URL.revokeObjectURL = realRevoke;
    }
  });
});
