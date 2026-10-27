import type { Phase } from "../stores/session.entity";

/** Presence: the orb is the state carrier. Presentational — props only. */
export function Orb({ phase }: { phase: Phase }) {
  return (
    <div className={`orb ${phase}`} aria-hidden>
      <span className="o1" />
      <span className="o2" />
      <span className="o3" />
      <span className="core" />
    </div>
  );
}
