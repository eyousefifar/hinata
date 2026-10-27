/** Microphone capture controller. Media objects are resources, not
 *  observable state — they live here, outside the stores (layers.md).
 *  The worklet converts to 16-bit PCM per 128-sample chunk and transfers
 *  the buffer (no copy, no Float32 across the bridge); the controller only
 *  ever concatenates. */

const WORKLET_SRC = `
class PcmTap extends AudioWorkletProcessor {
  process(inputs) {
    const ch = inputs[0][0];
    if (ch) {
      const pcm = new Int16Array(ch.length);
      for (let i = 0; i < ch.length; i++) {
        const s = Math.max(-1, Math.min(1, ch[i]));
        pcm[i] = s < 0 ? s * 0x8000 : s * 0x7fff;
      }
      this.port.postMessage(pcm, [pcm.buffer]);
    }
    return true;
  }
}
registerProcessor("pcm-tap", PcmTap);
`;

export class CaptureController {
  private chunks: Int16Array[] = [];
  private ctx: AudioContext | null = null;
  private stream: MediaStream | null = null;
  private node: AudioWorkletNode | null = null;

  async start(): Promise<void> {
    if (!navigator.mediaDevices?.getUserMedia) {
      throw new Error(
        `no microphone API in this webview (secureContext=${(window as any).isSecureContext}, mediaDevices=${typeof navigator.mediaDevices})`,
      );
    }
    // NS/AGC distort speech before the ASR sees it (parakeet was trained on
    // raw mics) — keep echo cancellation only.
    const stream = await navigator.mediaDevices.getUserMedia({
      audio: { channelCount: 1, echoCancellation: true, noiseSuppression: false, autoGainControl: false },
    });
    const ctx = new AudioContext({ sampleRate: 16000 });
    const url = URL.createObjectURL(new Blob([WORKLET_SRC], { type: "application/javascript" }));
    await ctx.audioWorklet.addModule(url);
    URL.revokeObjectURL(url);
    const node = new AudioWorkletNode(ctx, "pcm-tap");
    node.port.onmessage = (e) => this.chunks.push(e.data as Int16Array);
    ctx.createMediaStreamSource(stream).connect(node);
    this.chunks = [];
    this.stream = stream;
    this.ctx = ctx;
    this.node = node;
  }

  stop(): void {
    this.node?.disconnect();
    this.stream?.getTracks().forEach((t) => t.stop());
    void this.ctx?.close();
    this.node = null;
    this.stream = null;
    this.ctx = null;
  }

  /** The capture buffer so far, as 16 kHz int16 PCM — a fresh concat of the
   *  per-chunk arrays the worklet transferred (pure memcpy, no re-encode). */
  pcm(): Int16Array {
    const total = this.chunks.reduce((n, c) => n + c.length, 0);
    const pcm = new Int16Array(total);
    let off = 0;
    for (const c of this.chunks) {
      pcm.set(c, off);
      off += c.length;
    }
    return pcm;
  }

  /** RMS + peak of the buffer — the mic-level diagnostic. */
  levels(pcm: Int16Array): { rms: number; peak: number } {
    let sumSq = 0;
    let peak = 0;
    for (let i = 0; i < pcm.length; i++) {
      const v = pcm[i] / 32768;
      sumSq += v * v;
      const a = Math.abs(v);
      if (a > peak) peak = a;
    }
    return { rms: Math.sqrt(sumSq / Math.max(1, pcm.length)), peak };
  }
}

export const capture = new CaptureController();
