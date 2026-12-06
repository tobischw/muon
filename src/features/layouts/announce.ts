// Announces each layout suggestion made while Muon runs, an agent's or, in a shared project, a
// person's: a toast that stays until it's answered, and while Muon is in the background, a system
// notification. The thread keeps a line for it either way.
import { createElement } from "react";
import { toast } from "sonner";
import type { Envelope } from "@/lib/protocol";
import { sendNative } from "@/features/agents/notifications";
import { useExtensions } from "@/features/extensions/store";
import { youIn } from "@/features/multiplayer/people";
import { nativeNotificationsEnabled } from "@/features/preferences";
import { settingValue } from "@/features/preferences/store";
import { useRunners } from "@/features/runners/store";
import { useAgents } from "@/store/agents-store";
import { useHandledLayouts } from "./handled-store";
import { LayoutSuggestionToast } from "./LayoutSuggestionToast";
import { offerOf } from "./offer";
import { announces, isOwn, isPending, suggesterName, suggestionHeadline, toastId } from "./suggestions";
import { SUGGESTIONS_SETTING } from "./use-offer";

/** For each live event: a suggestion gets its toast, if it's news for you. */
export function announceLayoutSuggestion(env: Envelope): void {
  if (env.event.type !== "layoutSuggested" && env.event.type !== "layoutShared") return;
  const { agents, shared } = useAgents.getState();
  const agent = agents[env.agentId];
  // A newer one in the same batch takes its place, and is announced for its own event.
  const item = agent?.layoutSuggestion?.key === String(env.seq) ? agent.layoutSuggestion : null;
  if (!agent || !item) return;

  const { projectId } = agent.info;
  const you = youIn(projectId, useRunners.getState().list);
  const project = shared[projectId];
  const handled = useHandledLayouts.getState().byProject[projectId] ?? [];
  const pending = isPending(item, handled, isOwn(item, you, project));
  if (!announces(item, { now: Date.now(), enabled: settingValue<boolean>(SUGGESTIONS_SETTING, true), pending })) return;
  const offer = offerOf(item, useExtensions.getState().contributions?.layoutProfiles ?? []);
  if (!offer) return;

  const thread = agents[agent.info.rootId] ?? agent;
  const headline = suggestionHeadline(suggesterName(item, thread.info.title, you, project), offer.title);
  const id = toastId(projectId);
  // Keyed by the suggestion, so a newer one in its place starts over rather than inheriting a preview.
  toast.custom(() => createElement(LayoutSuggestionToast, { key: item.key, toastId: id, agentId: env.agentId, projectId, headline, offer }), {
    id,
    duration: Infinity,
    unstyled: true,
  });
  if (!document.hasFocus() && nativeNotificationsEnabled()) void sendNative(headline, offer.description);
}
