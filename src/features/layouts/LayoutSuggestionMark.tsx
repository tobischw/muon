import type { LayoutProfileContribution } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useExtensions } from "@/features/extensions/store";
import { useSharedProject, useYou } from "@/features/multiplayer/use-people";
import { useSetting } from "@/features/preferences/store";
import type { AgentState } from "@/store/agents";
import { useHandledKeys } from "./handled-store";
import { LayoutGlyph } from "./LayoutGlyph";
import { offerOf } from "./offer";
import { isOwn, isPending } from "./suggestions";
import { SUGGESTIONS_SETTING } from "./use-offer";

const NO_PROFILES: LayoutProfileContribution[] = [];

/** On a thread's row while a layout suggested in it waits for you: the layout, drawn small. */
export function LayoutSuggestionMark({ agent, className }: { agent: AgentState; className?: string }) {
  const { projectId } = agent.info;
  const enabled = useSetting<boolean>(SUGGESTIONS_SETTING, true);
  const handled = useHandledKeys(projectId);
  const you = useYou(projectId);
  const project = useSharedProject(projectId);
  const profiles = useExtensions((s) => s.contributions?.layoutProfiles ?? NO_PROFILES);
  const item = agent.layoutSuggestion;
  if (!enabled || !isPending(item, handled, item !== null && isOwn(item, you, project))) return null;
  const offer = offerOf(item, profiles);
  if (!offer) return null;
  const label = `Suggests a layout: ${offer.title}`;
  return (
    <span title={label} aria-label={label} className={cn("text-muted-foreground", className)}>
      <LayoutGlyph spec={offer.spec} className="block" />
    </span>
  );
}
