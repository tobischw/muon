import { CircleCheck, CircleSlash, CircleX } from "lucide-react";
import type { Outcome } from "@/lib/protocol";

export function OutcomeRow({ outcome }: { outcome: Outcome }) {
  switch (outcome.kind) {
    case "done":
      return (
        <div className="flex items-center gap-2.5 text-status-done">
          <CircleCheck className="size-4 shrink-0" />
          <span className="font-medium">Done</span>
        </div>
      );
    case "failed":
      return (
        <div className="flex items-start gap-2.5 text-status-failed">
          <CircleX className="mt-0.5 size-4 shrink-0" />
          <span className="selectable">{outcome.error}</span>
        </div>
      );
    case "cancelled":
      return (
        <div className="flex items-center gap-2.5 text-muted-foreground">
          <CircleSlash className="size-4 shrink-0" />
          Stopped
        </div>
      );
  }
}
