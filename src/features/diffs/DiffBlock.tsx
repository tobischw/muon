import { FileDiff } from "lucide-react";
import { useContext, type ComponentProps } from "react";
import { useTranscriptAgentId } from "@/features/chat/transcript-agent";
import { openDiff } from "./open";
import { DiffOriginContext } from "./origin";
import { fencedDiffs, unifiedDiffVersions } from "./versions";

/** A fenced diff in prose, with a way to open it in the diff editor when it came from a transcript item. */
export function DiffBlock({ body, ...props }: ComponentProps<"pre"> & { body: string }) {
  const agentId = useTranscriptAgentId();
  const origin = useContext(DiffOriginContext);
  const block = origin ? fencedDiffs(origin.text).indexOf(body) : -1;
  const open =
    agentId && origin && block >= 0
      ? () => openDiff(agentId, unifiedDiffVersions(body).path, { itemKey: origin.itemKey, block })
      : null;

  return (
    <div className="group/diff relative">
      <pre {...props} />
      {open && (
        <button
          type="button"
          onClick={open}
          className="absolute top-1.5 right-1.5 flex items-center gap-1 rounded bg-background px-1.5 py-0.5 text-xs text-muted-foreground opacity-0 transition-opacity group-hover/diff:opacity-100 hover:text-foreground focus-visible:opacity-100"
        >
          <FileDiff className="size-3" />
          Open diff
        </button>
      )}
    </div>
  );
}
