// Picking a next step: clear the row, then fill the composer, send, or run the app action.
import { toast } from "sonner";
import { useDone } from "@/features/agents/done-store";
import { sendFromComposer } from "@/features/chat/actions";
import { useDrafts } from "@/features/chat/drafts-store";
import { runCommand } from "@/features/extensions/contributions/commands";
import { openPort } from "@/features/processes/actions";
import { openPanel } from "@/features/workspace/open";
import type { AgentInfo } from "@/lib/protocol";
import { pickEffect, type NextStep } from "./next-steps";
import { useNextSteps } from "./next-steps-store";

/** `send`: a request goes to the agent at once (⌘-click) instead of into the composer. */
export function pickStep(info: AgentInfo, turn: number, step: NextStep, send: boolean): void {
  const id = info.id;
  useNextSteps.getState().clear(id, turn);
  const effect = pickEffect(step, send);
  switch (effect.kind) {
    case "fill":
      useDrafts.getState().restore(id, effect.text);
      return;
    case "send":
      // Like replying from the composer, it answers "Done with this thread?": not yet.
      useDone.getState().dismiss(id, turn);
      sendFromComposer(id, effect.text, "queue", []).catch((err) => toast.error("Couldn't send", { description: String(err) }));
      return;
    case "run":
      runStep(info, step);
  }
}

function runStep(info: AgentInfo, step: NextStep): void {
  switch (step.kind) {
    case "review":
      return openPanel({ kind: "sourceControl", rootId: info.id });
    case "preview":
      return openPort(step.port);
    case "command":
      void runCommand(step.command, { agentId: info.id, projectId: info.projectId, args: { agentId: info.id } });
      return;
    case "prompt":
      return;
  }
}
