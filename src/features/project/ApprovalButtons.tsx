import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import type { Decision, ServerTone } from "./tools-and-hooks";

/** Approve and Deny while undecided; afterwards a quiet way to change the decision. */
export function ApprovalButtons({ decision, onDecide }: { decision: Decision; onDecide: (approved: boolean) => void }) {
  return (
    <span className="flex shrink-0 gap-1">
      {decision !== "approved" && (
        <Button size="xs" variant={decision === "pending" ? "outline" : "ghost"} onClick={() => onDecide(true)}>
          Approve
        </Button>
      )}
      {decision !== "denied" && (
        <Button size="xs" variant="ghost" className="text-muted-foreground" onClick={() => onDecide(false)}>
          Deny
        </Button>
      )}
    </span>
  );
}

const TONE_CLASS: Record<ServerTone, string> = {
  ok: "bg-status-done",
  attention: "bg-status-waiting",
  failed: "bg-status-failed",
  off: "border border-muted-foreground",
};

export function ToneDot({ tone }: { tone: ServerTone }) {
  return <span aria-hidden className={cn("size-2 shrink-0 rounded-full", TONE_CLASS[tone])} />;
}
