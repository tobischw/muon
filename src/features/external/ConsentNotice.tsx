import { Button } from "@/components/ui/button";
import type { ExternalAgentSummary } from "@/lib/protocol";
import { consentText } from "./composer-mentions";

interface ConsentNoticeProps {
  agents: readonly ExternalAgentSummary[];
  onShare: () => void;
  onCancel: () => void;
}

/** Asked once per thread, before a mention first sends the conversation to someone outside Muon. */
export function ConsentNotice({ agents, onShare, onCancel }: ConsentNoticeProps) {
  const sinceLast = agents.filter((a) => a.share === "sinceLastMention").map((a) => a.name);
  return (
    <div role="alertdialog" aria-label="Share this thread?" className="flex flex-col gap-2 border-b px-4 py-3">
      <p className="text-sm">{consentText(agents)}</p>
      <p className="text-xs text-muted-foreground">
        Messages, replies and one line per tool step; no tool output or secrets. Files only as you allow.
        {sinceLast.length > 0 && ` ${sinceLast.join(", ")} only gets what's new since its last reply.`}
      </p>
      <div className="flex justify-end gap-1.5">
        <Button variant="ghost" size="sm" onClick={onCancel}>
          Cancel
        </Button>
        <Button size="sm" onClick={onShare} autoFocus>
          Share and send
        </Button>
      </div>
    </div>
  );
}
