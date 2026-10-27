// The root screen: an observer gluing stores to presentational components.
// All behavior lives in usecases/; all state in stores/ (layers.md).
import { useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { observer } from "mobx-react-lite";
import { Orb } from "./components/orb";
import { TurnFlow } from "./components/turn-flow";
import { Dock } from "./components/dock";
import { historyStore, type Msg } from "./stores/history.entity";
import { sessionStore } from "./stores/session.entity";
import { ttsStore } from "./stores/tts.entity";
import { pumpSynthesis, playLoop } from "./usecases/tts";
import { startRecording } from "./usecases/start-recording";
import { stopRecording } from "./usecases/stop-recording";
import { bargeIn } from "./usecases/barge-in";
import { clearHistory } from "./usecases/clear-history";



export const App = observer(function App() {
  const { phase, transcript, reply, timings, error, activity } = sessionStore;
  const { turns } = historyStore;

  useEffect(() => {
    invoke("log_line", {
      msg: `[probe] ${JSON.stringify({
        secureContext: (window as any).isSecureContext,
        mediaDevices: typeof navigator.mediaDevices,
        tauri: typeof (window as any).__TAURI_INTERNALS__,
      })}`,
    }).catch(() => {});
    invoke<Msg[]>("history_load")
      .then((turns) => {
        if (turns.length) historyStore.setTurns(turns);
      })
      .catch(() => {});
    invoke<string[]>("selftest")
      .then((r) => invoke("log_line", { msg: `[selftest] ${r.join(" | ")}` }))
      .catch((e) => invoke("log_line", { msg: `[selftest] FAILED ${e}` }));
  }, []);

  // Proactive voice: the alarm scheduler speaks on its own.
  useEffect(() => {
    const un = listen<string>("assistant_due", (e) => {
      sessionStore.bumpSession();
      ttsStore.stopAll();
      const sessionId = sessionStore.sessionId;
      sessionStore.setPhase("speaking");
      ttsStore.enqueueSentence(e.payload);
      pumpSynthesis(sessionId);
      void playLoop(sessionId);
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  useEffect(() => {
    const down = (e: KeyboardEvent) => {
      if (e.code === "Space" && !e.repeat) {
        e.preventDefault();
        sessionStore.phase === "recording" ? void stopRecording() : void startRecording();
      }
      if (e.code === "Escape") {
        e.preventDefault();
        bargeIn();
      }
    };
    window.addEventListener("keydown", down);
    return () => window.removeEventListener("keydown", down);
  }, []);

  return (
    <main className="capsule">
      <header className="bar" data-tauri-drag-region>
        <span className={`dot ${phase}`} />
        <span className="brand">hinata</span>
        <span className="spacer" data-tauri-drag-region />
        {turns.length > 0 && (
          <button className="ghost" onClick={clearHistory} title="Forget the conversation">
            forget
          </button>
        )}
      </header>

      <Orb phase={phase} />
      <TurnFlow
        history={turns}
        transcript={transcript}
        reply={reply}
        activity={activity}
        timings={timings}
      />

      <Dock
        phase={phase}
        onToggle={() => (phase === "recording" ? void stopRecording() : void startRecording())}
      />
      {error && <p className="err">{error}</p>}
    </main>
  );
});
