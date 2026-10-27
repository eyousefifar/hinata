import type { Phase } from "../stores/session.entity";

type Props = { phase: Phase; onToggle: () => void };

export function Dock({ phase, onToggle }: Props) {
  return (
    <footer className="dock">
      <button
        className={`ptt ${phase}`}
        onClick={onToggle}
      >
        {phase === "recording" ? "■ stop" : "● speak"}
      </button>
      <span className="hint">{phase === "idle" ? "tap speak or space" : phase}</span>
    </footer>
  );
}
