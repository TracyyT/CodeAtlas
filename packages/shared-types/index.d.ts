import type { Params } from "./params";
import type { Results } from "./results";

export type * from "./results";
export type { ConfigOverrides, GraphQuery, ImpactOptions, Params, RevisionParam } from "./params";

export type Method = keyof Params;
export type ParamsOf<M extends Method> = Params[M];
export type ResultOf<M extends Method> = Results[M];

export interface ServiceFailure {
  code: string;
  message: string;
}
