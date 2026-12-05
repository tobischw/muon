// The transcript's one-line account of a hook that changed something. Pure.
import type { HookDecision, HookEvent } from "@/lib/protocol";

export interface HookRun {
  event: HookEvent;
  ok: boolean;
  decision: HookDecision | null;
  rewrote: boolean;
  addedContext: boolean;
}

/** What the hook did, after its name: "blocked a tool call", "kept the agent working", … */
export function hookAction(run: HookRun): string {
  // A guard that can't run still blocks the calls it guards (its `failClosed`).
  if (!run.ok) return run.decision ? `couldn't run and ${decisionPhrase(run.event, run.decision)}` : "hook failed";
  const decided = run.decision ? decisionPhrase(run.event, run.decision) : null;
  const changes = [decided, run.rewrote ? rewritePhrase(run.event) : null, run.addedContext ? "added context" : null].filter(
    (phrase): phrase is string => phrase !== null,
  );
  return changes.join(", ") || "ran";
}

function decisionPhrase(event: HookEvent, decision: HookDecision): string {
  switch (event) {
    case "PreToolUse":
      if (decision === "allow") return "approved a tool call";
      if (decision === "ask") return "asked you to approve a tool call";
      return "blocked a tool call";
    case "PermissionRequest":
      return decision === "allow" ? "approved a permission request" : "denied a permission request";
    case "UserPromptSubmit":
      return "blocked the message";
    case "PostToolUse":
      return "sent feedback on a tool call";
    case "Stop":
    case "SubagentStop":
      return "kept the agent working";
    case "SessionStart":
    case "Notification":
      return decision;
  }
}

function rewritePhrase(event: HookEvent): string {
  return event === "UserPromptSubmit" ? "rewrote the message" : "changed a tool call";
}
