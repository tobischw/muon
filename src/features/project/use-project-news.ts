// News that a project's context document or memory changed, as a key that loads refetch on.
import { useEffect, useRef, useState } from "react";
import { onEngineEvent } from "@/lib/api";
import type { ProjectId } from "@/lib/protocol";
import { useComputer } from "@/features/multiplayer/use-people";

type ProjectNews = "contextChanged" | "memoryChanged";

/**
 * Changes whenever the engine says `news` happened to `projectId`: here, or on the host of a
 * project someone shares with you. Also when that host comes back online, since its news is live
 * only and some may have been missed meanwhile.
 */
export function useProjectNews(projectId: ProjectId, news: ProjectNews): string {
  const [count, setCount] = useState(0);
  const offline = useComputer(projectId)?.offline ?? false;
  const wasOffline = useRef(offline);

  useEffect(() => {
    const unlisten = onEngineEvent((event) => {
      if (event.type === news && event.projectId === projectId) setCount((n) => n + 1);
    });
    return () => void unlisten.then((stop) => stop());
  }, [projectId, news]);

  useEffect(() => {
    if (wasOffline.current && !offline) setCount((n) => n + 1);
    wasOffline.current = offline;
  }, [offline]);

  return `${projectId}:${count}`;
}
