import { configure } from "mobx";

/** MobX law (docs/architecture/layers.md): every mutation happens inside an
 *  action — entity methods or runInAction in a usecase. This makes a missed
 *  action a loud exception instead of a silent stale render. */
export function configureMobx() {
  configure({ enforceActions: "always", reactionRequiresObservable: true });
}
