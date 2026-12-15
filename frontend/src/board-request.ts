import { useEffect, useRef } from "react";
import { flushSync } from "react-dom";
import type { BoardHost } from "./contract";

// A replacement request owns the loading flag. Late errors and results belong to the old view.
export function useBoardRequest(host: BoardHost) {
  const epoch = useRef(0);
  const busy = useRef(false);

  function invalidate(waiting = false) {
    epoch.current++;
    busy.current = waiting;
  }

  useEffect(() => () => invalidate(), []);

  async function run<T>(request: (commit: (update: () => void) => void) => Promise<T>) {
    const token = ++epoch.current;
    busy.current = true;
    try {
      const result = await request(update => {
        if (token !== epoch.current) return;
        // A detached card is rendered before the host swaps it into the document.
        if (host.root.isConnected) update();
        else flushSync(update);
      });
      if (token === epoch.current) return result;
    } catch (cause) {
      if (token === epoch.current) throw cause;
    } finally {
      if (token === epoch.current) busy.current = false;
    }
  }

  return { run, invalidate, busy, epoch };
}
