import { COLUMN, COLUMN_INSET } from "@/features/chat/column";
import { openPreferencesAt } from "@/features/preferences/host";
import { api } from "@/lib/api";
import type { RunnerId } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { connectionNotice } from "./runners";
import { RUNNERS } from "./settings";
import { useRunner } from "./store";

/** One quiet line above a remote thread's composer while its runner can't be reached. */
export function RunnerNotice({ runnerId }: { runnerId: RunnerId | undefined }) {
  const notice = connectionNotice(useRunner(runnerId));
  if (!notice) return null;
  return (
    <div className={cn(COLUMN, "pt-2")}>
      <p role="status" className={cn(COLUMN_INSET, "text-sm text-muted-foreground")}>
        {notice.text}
        {notice.repair && (
          <>
            {" "}
            <button
              type="button"
              onClick={() => openPreferencesAt(RUNNERS)}
              className="text-foreground underline-offset-2 hover:underline"
            >
              Pair again in Settings
            </button>
          </>
        )}
        {notice.reconnect && runnerId && (
          <>
            {" "}
            <button type="button" onClick={() => void api.reconnectRunner(runnerId)} className="text-foreground underline-offset-2 hover:underline">
              Reconnect
            </button>
          </>
        )}
      </p>
    </div>
  );
}
