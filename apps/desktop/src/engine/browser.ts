import type { Event } from "@codeatlas/shared-types";
import { createCall, type Engine, toEngineError } from "./engine";

/** Talks to the development bridge in `bridge.ts`. */
export async function browserEngine(): Promise<Engine> {
  const session = crypto.randomUUID();
  const events = new EventSource(`/__engine/events?session=${session}`);
  await new Promise<void>((resolve, reject) => {
    events.onopen = () => resolve();
    events.onerror = () => reject(new Error("The engine could not be started"));
  });
  const post = async (body: unknown) => {
    const response = await fetch(`/__engine/call?session=${session}`, {
      method: "POST",
      headers: { "x-codeatlas": "1" },
      body: JSON.stringify(body),
    });
    if (!response.ok) throw new Error(`The engine answered with status ${response.status}`);
    return (await response.json()) as { result?: unknown; error?: unknown };
  };
  return {
    call: createCall({
      async send(id, message) {
        const answer = await post({ id, ...message });
        if (answer.error) throw toEngineError(answer.error);
        return answer.result;
      },
      cancel: (id) => void post({ id, method: "cancel" }),
    }),
    subscribe(listener) {
      const receive = (message: MessageEvent<string>) => listener(JSON.parse(message.data) as Event);
      events.addEventListener("message", receive);
      return () => events.removeEventListener("message", receive);
    },
    pickFolder: () => Promise.resolve(undefined),
    samplePath: async () => (await (await fetch("/__engine/sample")).json()) as string,
  };
}
