import { makeAutoObservable } from "mobx";

export type Phase = "idle" | "recording" | "thinking" | "speaking";
export type Timings = {
  sttMs?: number;
  firstTokenMs?: number;
  firstSentenceMs?: number;
  firstAudioMs?: number;
};

export type CommittedTurn = { user?: string; assistant?: string };

/** The live turn: phase, session generation, capture transcript, streamed
 *  reply, tool activity, timings, errors. Pure data — no I/O, no React
 *  (docs/architecture/layers.md). */
export class SessionEntity {
  phase: Phase = "idle";
  /** Barge-in generation: async loops snapshot it and stop when it moves. */
  sessionId = 0;
  turnActive = false;
  transcript = "";
  reply = "";
  timings: Timings = {};
  error = "";
  activity: string[] = [];
  tEndSpeech = 0;

  constructor() {
    makeAutoObservable(this, {}, { autoBind: true });
  }

  setPhase(phase: Phase): void {
    this.phase = phase;
  }

  bumpSession(): void {
    this.sessionId += 1;
  }

  setTranscript(text: string): void {
    this.transcript = text;
  }

  appendReply(delta: string): void {
    this.reply += delta;
  }

  setTiming(key: keyof Timings, ms: number): void {
    if (this.timings[key] === undefined) {
      this.timings = { ...this.timings, [key]: ms };
    }
  }

  setError(message: string): void {
    this.error = message;
  }

  pushActivity(chip: string): void {
    this.activity = [...this.activity.slice(-2), chip];
  }

  markEndOfSpeech(): void {
    this.tEndSpeech = Date.now();
  }

  beginTurn(): void {
    this.turnActive = true;
  }

  endTurn(): void {
    this.turnActive = false;
  }

  /** Finalize the live turn: return what was said and clear the live block
   *  atomically — the fix for the doubled-render class of bug. */
  finalizeTurn(): CommittedTurn {
    const turn: CommittedTurn = {};
    const user = this.transcript.trim();
    const assistant = this.reply.trim();
    if (user) turn.user = user;
    if (assistant) turn.assistant = assistant;
    this.transcript = "";
    this.reply = "";
    this.activity = [];
    this.turnActive = false;
    return turn;
  }

  clearLive(): void {
    this.transcript = "";
    this.reply = "";
    this.activity = [];
    this.error = "";
    this.timings = {};
  }

  reset(): void {
    this.phase = "idle";
    this.sessionId += 1;
    this.turnActive = false;
    this.clearLive();
  }
}

export const sessionStore = new SessionEntity();
