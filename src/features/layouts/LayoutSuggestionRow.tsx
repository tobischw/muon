import { useMemo } from "react";
import type { AgentId, LayoutProfileContribution, ProjectId } from "@/lib/protocol";
import { useExtensions } from "@/features/extensions/store";
import { authorName } from "@/features/multiplayer/people";
import { useAuthor } from "@/features/multiplayer/use-people";
import type { LayoutItem } from "@/store/agents";
import { applySuggestion } from "./actions";
import { LayoutGlyph } from "./LayoutGlyph";
import { offerOf } from "./offer";
import { transcriptLine } from "./suggestions";

const NO_PROFILES: LayoutProfileContribution[] = [];

/** A layout suggested in the thread, as one quiet line that can apply it whenever you like. */
export function LayoutSuggestionRow({ agentId, projectId, item }: { agentId: AgentId; projectId: ProjectId; item: LayoutItem }) {
  const profiles = useExtensions((s) => s.contributions?.layoutProfiles ?? NO_PROFILES);
  const offer = useMemo(() => offerOf(item, profiles), [item, profiles]);
  const who = authorName(useAuthor(projectId, item.by));
  const about = offer ? [offer.description, offer.reason].filter(Boolean).join(". ") : undefined;
  return (
    <div className="flex items-start gap-2.5 text-sm text-muted-foreground" title={about}>
      {offer && <LayoutGlyph spec={offer.spec} className="mt-[3px]" />}
      <span>
        {transcriptLine(item, who)}
        {offer && (
          <>
            {" "}
            <button type="button" onClick={() => applySuggestion(agentId, offer)} className="text-foreground underline-offset-2 hover:underline">
              Apply
            </button>
          </>
        )}
      </span>
    </div>
  );
}
