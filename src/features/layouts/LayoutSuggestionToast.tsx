import { useEffect, useReducer } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import type { AgentId, ProjectId } from "@/lib/protocol";
import { useSetting } from "@/features/preferences/store";
import { useAgents } from "@/store/agents-store";
import { answerOffer, applySuggestion, undoLayout } from "./actions";
import { useHandledKeys } from "./handled-store";
import { LayoutWireframe } from "./LayoutGlyph";
import type { LayoutOffer } from "./offer";
import { nextStep, OFFERED, type ToastAction } from "./suggestions";
import { SUGGESTIONS_SETTING } from "./use-offer";

interface LayoutSuggestionToastProps {
  toastId: string;
  /** The agent that suggested it, or the thread a person's suggestion is in. */
  agentId: AgentId;
  projectId: ProjectId;
  /** "Landing page suggests a layout: Website". */
  headline: string;
  offer: LayoutOffer;
}

/**
 * A suggested layout, until it's answered: what it looks like and what it changes, then Apply,
 * Preview (with Keep and Undo) or Dismiss. It closes once the suggestion is applied or passed on
 * anywhere, its thread is deleted, or suggestions are turned off.
 */
export function LayoutSuggestionToast({ toastId, agentId, projectId, headline, offer }: LayoutSuggestionToastProps) {
  const [step, dispatch] = useReducer(nextStep, OFFERED);
  const handled = useHandledKeys(projectId).includes(offer.key);
  const enabled = useSetting<boolean>(SUGGESTIONS_SETTING, true);
  const gone = useAgents((s) => s.agents[agentId] === undefined);

  useEffect(() => {
    if (handled || !enabled || gone) dispatch({ type: "handledElsewhere" });
  }, [handled, enabled, gone]);
  useEffect(() => {
    if (step.kind === "answered") toast.dismiss(toastId);
  }, [step, toastId]);

  const act = (action: ToastAction, run: () => void) => () => {
    run();
    dispatch(action);
  };
  const preview = () => {
    const tabId = applySuggestion(agentId, offer, { preview: true });
    if (tabId) dispatch({ type: "preview", tabId });
  };
  const previewing = step.kind === "previewing" ? step : null;

  return (
    <div className="flex w-[356px] gap-3.5 rounded-lg border bg-popover p-4 text-popover-foreground shadow-lg">
      <LayoutWireframe spec={offer.spec} className="mt-0.5 text-foreground" />
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <p className="text-sm font-medium">{previewing ? `Previewing ${offer.title}` : headline}</p>
        <p className="text-xs text-muted-foreground">{previewing ? "Keep it, or go back to your layout." : offer.description}</p>
        {!previewing && offer.reason && <p className="text-xs text-muted-foreground">{offer.reason}</p>}
        <div className="mt-2.5 flex gap-1.5">
          {previewing ? (
            <>
              <Button size="xs" onClick={act({ type: "keep" }, () => answerOffer(projectId, offer))}>
                Keep
              </Button>
              <Button size="xs" variant="outline" onClick={act({ type: "undo" }, () => undoLayout(previewing.tabId))}>
                Undo
              </Button>
            </>
          ) : (
            <>
              <Button size="xs" onClick={act({ type: "apply" }, () => applySuggestion(agentId, offer))}>
                Apply
              </Button>
              <Button size="xs" variant="outline" onClick={preview}>
                Preview
              </Button>
              <Button size="xs" variant="ghost" className="text-muted-foreground" onClick={act({ type: "dismiss" }, () => answerOffer(projectId, offer))}>
                Dismiss
              </Button>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
