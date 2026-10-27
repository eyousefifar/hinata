import { makeAutoObservable } from "mobx";

/** The speech pipeline as explicit state: sentences waiting to be
 *  synthesized, synthesized audio waiting to play, and the element currently
 *  playing. The old code expressed this as five loosely-coupled refs. */

/** Release the Blob URL backing a finished/discarded element — audio from
 *  tts_speak arrives as a Blob URL, and leaking one per sentence adds up. */
function release(audio: HTMLAudioElement): void {
  if (audio.src.startsWith("blob:")) URL.revokeObjectURL(audio.src);
  audio.src = "";
}

export class TtsQueueEntity {
  pending: string[] = [];
  ready: HTMLAudioElement[] = [];
  current: HTMLAudioElement | null = null;
  playing = false;
  synthBusy = false;

  constructor() {
    makeAutoObservable(this, {}, { autoBind: true });
  }

  /** Nothing left to synthesize and no audio waiting; an element may still
   *  be on the air. This is the only exit playLoop can rely on — `drained`
   *  requires !playing, and playLoop itself holds `playing` until after its
   *  exit check, so a drained check inside it can never fire. */
  get settled(): boolean {
    return !this.synthBusy && this.pending.length === 0 && this.ready.length === 0;
  }

  /** True when nothing is playing, synthesizing, or waiting. The commit
   *  signal for a finished turn. */
  get drained(): boolean {
    return this.settled && !this.playing;
  }

  enqueueSentence(text: string): void {
    this.pending.push(text);
  }

  takePending(): string | undefined {
    return this.pending.shift();
  }

  pushReady(audio: HTMLAudioElement): void {
    this.ready.push(audio);
  }

  takeReady(): HTMLAudioElement | undefined {
    return this.ready.shift();
  }

  beginPlaying(audio: HTMLAudioElement): void {
    this.current = audio;
    this.playing = true;
  }

  finishPlaying(audio: HTMLAudioElement): void {
    const i = this.ready.indexOf(audio);
    if (i >= 0) this.ready.splice(i, 1);
    release(audio);
    this.current = null;
  }

  setSynthBusy(busy: boolean): void {
    this.synthBusy = busy;
  }

  setPlaying(playing: boolean): void {
    this.playing = playing;
  }

  /** Barge-in: silence everything now. Synthesis in flight is discarded. */
  stopAll(): void {
    if (this.current) {
      this.current.pause();
      release(this.current);
      this.current = null;
    }
    for (const a of this.ready) release(a);
    this.ready = [];
    this.pending = [];
    this.playing = false;
    this.synthBusy = false;
  }

  reset(): void {
    this.stopAll();
  }
}

export const ttsStore = new TtsQueueEntity();
