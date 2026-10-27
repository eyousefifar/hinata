import type { Msg } from "../stores/history.entity";
import type { Timings } from "../stores/session.entity";

type Props = {
  history: Msg[];
  transcript: string;
  reply: string;
  activity: string[];
  timings: Timings;
};

/** The one text flow: committed history (faded) above the live exchange.
 *  Roles are typography, never boxes. Presentational — props only. */
export function TurnFlow({ history, transcript, reply, activity, timings }: Props) {
  const live = transcript || reply || activity.length > 0;
  return (
    <section className="flow">
      {history.map((m, i) => (
        <p key={i} className={`turn ${m.role}`}>
          {m.content}
        </p>
      ))}
      {live && (
        <div className="live">
          {activity.map((a, i) => (
            <span key={i} className="chip">
              {a}
            </span>
          ))}
          {transcript && <p className="turn user now-you">{transcript}</p>}
          <p className="turn assistant now-her">{reply || <span className="dim">…</span>}</p>
          {timings.firstAudioMs !== undefined && (
            <p className="timing">
              heard in {timings.sttMs ?? 0}ms · voice at {(timings.firstAudioMs / 1000).toFixed(1)}s
            </p>
          )}
        </div>
      )}
    </section>
  );
}
