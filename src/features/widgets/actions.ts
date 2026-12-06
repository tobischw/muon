// What a widget button does outside the widget itself. Failures surface as toasts.
import { toast } from "sonner";
import type { AgentId, WidgetAction } from "@/lib/protocol";
import { openArtifact } from "@/features/artifacts/open";
import { openLink } from "@/features/browser/open";
import { openFileRef } from "@/features/chat/items/media/open-file-ref";

function copyWithToast(text: string): void {
  navigator.clipboard.writeText(text).then(
    () => toast.success("Copied"),
    (err: unknown) => toast.error("Couldn't copy", { description: String(err) }),
  );
}

/** The actions that need nothing back from the agent. */
export type LocalAction = Extract<WidgetAction, { kind: "open_url" | "open_file" | "open_artifact" | "copy" }>;

export function performLocal(agentId: AgentId, action: LocalAction): void {
  switch (action.kind) {
    case "open_url":
      return openLink(action.url);
    case "open_file":
      return openFileRef(agentId, { path: action.path, line: action.line ?? undefined });
    case "open_artifact":
      return openArtifact(agentId, action.path);
    case "copy":
      return copyWithToast(action.text);
  }
}
