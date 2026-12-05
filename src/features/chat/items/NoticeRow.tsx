import { Info } from "lucide-react";
import type { ProjectId } from "@/lib/protocol";
import { openProjectOverview } from "@/features/project/actions";

interface NoticeRowProps {
  message: string;
  /** Set for MCP servers or hooks waiting for approval: links to the project overview, where they're approved. */
  approvalsIn?: ProjectId;
}

export function NoticeRow({ message, approvalsIn }: NoticeRowProps) {
  return (
    <div className="flex items-start gap-2.5 text-sm text-muted-foreground">
      <Info className="mt-0.5 size-4 shrink-0" />
      <span>
        {message}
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
      </span>
    </div>
  );
}
