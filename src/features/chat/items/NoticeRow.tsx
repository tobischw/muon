import { Info } from "lucide-react";
import type { ProjectId } from "@/lib/protocol";
import { useNow } from "@/hooks/use-now";
import { openProjectOverview } from "@/features/project/actions";

interface NoticeRowProps {
  message: string;
  /** Set for MCP servers or hooks waiting for approval: links to the project overview, where they're approved. */
  approvalsIn?: ProjectId;
  /** Set while a retried model call waits: when it's tried again. */
  retryAt?: number;
  /** Set on the notice a failed turn ended with: runs its last step again. */
  onRetry?: () => void;
  /** Set on the notice a turn cut off by Muon closing ended with: continues it. */
  onResume?: () => void;
}

export function NoticeRow({ message, approvalsIn, retryAt, onRetry, onResume }: NoticeRowProps) {
  const now = useNow(retryAt !== undefined);
  const seconds = retryAt === undefined ? null : Math.max(0, Math.ceil((retryAt - now) / 1000));
  return (
    <div className="flex items-start gap-2.5 text-sm text-muted-foreground">
      <Info className="mt-0.5 size-4 shrink-0" />
      <span>
        {message}
        {seconds !== null && <span className="tabular-nums"> · {seconds > 0 ? `retrying in ${seconds}s` : "retrying"}</span>}
        {approvalsIn && (
          <>
            {" "}
            <button
              type="button"
              onClick={() => openProjectOverview(approvalsIn)}
              className="text-foreground underline-offset-2 hover:underline"
            >
              Review
            </button>
          </>
        )}
        {onRetry && (
          <>
            {" "}
            <button type="button" onClick={onRetry} className="text-foreground underline-offset-2 hover:underline">
              Retry
            </button>
          </>
        )}
        {onResume && (
          <>
            {" "}
            <button type="button" onClick={onResume} className="text-foreground underline-offset-2 hover:underline">
              Resume
            </button>
          </>
        )}
      </span>
    </div>
  );
}
