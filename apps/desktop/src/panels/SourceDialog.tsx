import { useEffect, useMemo, useRef } from "react";
import { engine } from "../engine/engine";
import { useRequest } from "../engine/useRequest";
import { attempt, type SourceTarget, useWorkspace, viewSource } from "../state/workspace";

export function SourceDialog() {
  const source = useWorkspace((s) => s.source);
  return source && <OpenSource source={source} />;
}

/** Must match the line height of `.source` in the stylesheet. */
const LINE = 18;

function OpenSource({ source }: { source: SourceTarget }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const { data, error } = useRequest("source", { file: source.file });
  const host = engine();
  useEffect(() => {
    const element = dialog.current;
    element?.showModal();
    return () => element?.close();
  }, []);
  useEffect(() => {
    if (data) scroller.current?.scrollTo({ top: Math.max(0, (source.startLine - 6) * LINE) });
  }, [data, source.startLine]);
  // Two text nodes stay fast for files with tens of thousands of lines.
  const numbers = useMemo(
    () => (data ? data.text.split("\n").map((_, i) => i + 1).join("\n") : ""),
    [data],
  );
  return (
    <dialog ref={dialog} className="source-dialog" aria-label={source.file} onClose={() => viewSource(null)}>
      <header>
        <code>{source.file}</code>
        {host.openInEditor && (
          <button type="button" onClick={() => attempt(host.openInEditor?.(source.file, source.startLine))}>
            Open in VS Code
          </button>
        )}
        <button type="button" onClick={() => dialog.current?.close()}>
          Close
        </button>
      </header>
      {error && <p className="message">{error.message}</p>}
      {data && (
        <div className="source" ref={scroller} tabIndex={0} role="region" aria-label="Source code">
          <div
            className="source-mark"
            style={{ top: (source.startLine - 1) * LINE, height: (source.endLine - source.startLine + 1) * LINE }}
          />
          <pre aria-hidden="true">{numbers}</pre>
          <pre>{data.text}</pre>
        </div>
      )}
    </dialog>
  );
}
