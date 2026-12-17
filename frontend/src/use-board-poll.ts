import { useRef, useState, type RefObject } from "react";
import { localCalendarDate } from "./controls";
import { errorMessage, type BoardHost } from "./contract";

export function useBoardPoll(
  host: BoardHost, canPoll: () => boolean, displayedDate: RefObject<string>, refreshCurrent: () => Promise<boolean>,
) {
  const [liveError, setLiveError] = useState("");
  const polling = useRef(false);
  const lastRevision = useRef<number | undefined>(undefined);

  async function poll() {
    if (polling.current || !canPoll()) return;
    polling.current = true;
    try {
      const { revision } = await host.tool("ui_board_revision", host.card ? { read_only: true } : {});
      if ((revision !== lastRevision.current || displayedDate.current !== localCalendarDate()) && canPoll()) {
        if (await refreshCurrent()) lastRevision.current = revision;
      }
      setLiveError("");
    } catch (cause) {
      setLiveError(errorMessage(cause));
    } finally {
      polling.current = false;
    }
  }

  return { poll, liveError };
}
