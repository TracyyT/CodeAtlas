import type { Method, ParamsOf, ResultOf } from "@codeatlas/shared-types";
import { useEffect, useState } from "react";
import { useWorkspace } from "../state/workspace";
import { engine, type EngineError, toEngineError } from "./engine";

export interface Loaded<T> {
  data: T | undefined;
  error: EngineError | undefined;
  loading: boolean;
}

/**
 * Loads a result and loads it again when the parameters or the analysis
 * change. The previous result stays available meanwhile. `null` as method
 * skips the request.
 */
export function useRequest<M extends Method>(method: M | null, params: ParamsOf<M>): Loaded<ResultOf<M>> {
  const generation = useWorkspace((s) => s.overview?.generation);
  const root = useWorkspace((s) => s.overview?.root);
  const key = method && generation !== undefined ? JSON.stringify([method, params, generation, root]) : null;
  const [state, setState] = useState<{ key: string | null; root?: string | undefined } & Omit<Loaded<ResultOf<M>>, "loading">>({
    key: null,
    data: undefined,
    error: undefined,
  });

  useEffect(() => {
    if (key === null) return;
    const [name, args, , origin] = JSON.parse(key) as [M, ParamsOf<M>, number, string];
    const controller = new AbortController();
    const host = engine() as { call(m: M, p: ParamsOf<M>, s: AbortSignal): Promise<ResultOf<M>> };
    host.call(name, args, controller.signal).then(
      (data) => {
        if (!controller.signal.aborted) setState({ key, root: origin, data, error: undefined });
      },
      (error: unknown) => {
        if (!controller.signal.aborted) setState({ key, root: origin, data: undefined, error: toEngineError(error) });
      },
    );
    return () => controller.abort();
  }, [key]);

  // Results of another repository must not appear, not even briefly.
  if (key === null || state.root !== root) return { data: undefined, error: undefined, loading: key !== null };
  return { data: state.data, error: state.error, loading: state.key !== key };
}
