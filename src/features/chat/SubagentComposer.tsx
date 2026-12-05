import { toast } from "sonner";
import { sendBlocked } from "@/features/runners/runners";
import { useRunner } from "@/features/runners/store";
import { api } from "@/lib/api";
import type { AgentOptions } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { isActive, type AgentState } from "@/store/agents";
import { COLUMN } from "./column";
import { Composer } from "./Composer";
import { ContextMeter } from "./ContextMeter";
import { useDrafts } from "./drafts-store";

/** Direct chat with a subagent that isn't running: each message runs a new turn and its parent is told. */
export function SubagentComposer({ agent }: { agent: AgentState }) {
  const { id, title, options } = agent.info;
  // Kept like a thread's draft, so text put in from elsewhere (e.g. asking about a task) lands here.
  const draft = useDrafts((s) => s.drafts[id] ?? "");
  const restored = useDrafts((s) => s.restored[id] ?? 0);
  const setDraft = useDrafts((s) => s.setDraft);
  const blocked = sendBlocked(useRunner(agent.info.runner));
  if (isActive(agent.status)) {
    return (
      <div className={cn(COLUMN, "flex items-center justify-center gap-2 pt-2 pb-4 text-sm text-muted-foreground")}>
        <p>You can message it once it finishes</p>
        <ContextMeter context={agent.context} />
      </div>
    );
  }

  const configure = (next: AgentOptions) =>
    api.configureAgent(id, next).catch((err) => toast.error("Couldn't change settings", { description: String(err) }));

  return (
    <div>
      <p className="px-6 pt-2 text-center text-xs text-muted-foreground">
        Its parent sees what you send.
      </p>
      <Composer
        options={options}
        onOptionsChange={configure}
        context={agent.context}
        onSend={(text) => api.sendMessage(id, text)}
        placeholder={`Message ${title}`}
        errorTitle={`Couldn't message ${title}`}
        draft={draft}
        onDraftChange={(text) => setDraft(id, text)}
        focusKey={restored}
        blocked={blocked}
      />
    </div>
  );
}
