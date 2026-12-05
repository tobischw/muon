import { useState } from "react";
import { toast } from "sonner";
import { Input } from "@/components/ui/input";
import { useExtensions } from "@/features/extensions/store";
import { browseContributions } from "@/features/extensions/view";
import { api } from "@/lib/api";
import type { ExternalAgentSummary, FileAccess } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useWorkspace } from "@/store/workspace";
import { AgentOrigin } from "./AgentOrigin";
import { AgentSwitch } from "./AgentSwitch";
import { saveFilePolicy } from "./file-policy";
import { ACCESS_LABEL, accessChoices, policySummary, withAccess, withoutGlob } from "./files";
import { ParticipantAvatar } from "./ParticipantAvatar";
import { shareSummary } from "./share";
import { reloadExternalAgents, useExternalAgents } from "./store";

/**
 * External agents from extensions and `~/.muon/agents`: a switch to turn each off, where it comes
 * from, a token field for those that need one, and their file access in the project in front.
 */
export function ExternalAgentsSection() {
  const projectId = useExtensions((s) => s.projectId);
  const project = useWorkspace((s) => s.projects.find((p) => p.id === projectId));
  const agents = useExternalAgents(project?.id ?? null);
  return (
    <div className="flex flex-col gap-1 py-2 pl-5">
      <p className="pb-2 text-sm text-muted-foreground">
        Mention one in a thread with <span className="font-mono">@name</span>. Muon asks before it first shares a thread.
        Add your own as JSON in <span className="font-mono">~/.muon/agents/</span>. One that's off can't be mentioned;
        threads it's in keep their history.
      </p>
      {agents.length === 0 && <p className="py-2 text-sm text-muted-foreground">None yet. Extensions can add them.</p>}
      {agents.map((agent) => (
        <AgentRow key={agent.id} agent={agent} projectId={project?.id ?? null} projectName={project?.name ?? null} />
      ))}
      <button
        type="button"
        onClick={() => browseContributions("externalAgents")}
        className="self-start py-2 text-sm text-muted-foreground underline-offset-2 hover:text-foreground hover:underline"
      >
        Find more agents…
      </button>
    </div>
  );
}

const AUTH_LABEL: Record<ExternalAgentSummary["auth"], string | null> = {
  none: null,
  ready: "Signed in",
  missing: "Needs a token",
};

interface AgentRowProps {
  agent: ExternalAgentSummary;
  /** File access is set per project; without one, the row shows what the agent declares. */
  projectId: string | null;
  projectName: string | null;
}

function AgentRow({ agent, projectId, projectName }: AgentRowProps) {
  const auth = AUTH_LABEL[agent.auth];
  return (
    <div className="flex items-start gap-3 border-b py-3 last:border-b-0">
      <ParticipantAvatar name={agent.name} icon={agent.icon} className={cn("mt-0.5 size-7", !agent.enabled && "opacity-50")} />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <div className="flex items-center gap-2">
          <span className={cn("font-medium", !agent.enabled && "text-muted-foreground")}>{agent.name}</span>
          <span className="truncate text-xs text-muted-foreground">{agent.source}</span>
          <span className="flex-1" />
          {agent.enabled && auth && <span className="shrink-0 text-xs text-muted-foreground">{auth}</span>}
          {!agent.enabled && <span className="shrink-0 text-xs text-muted-foreground">Off</span>}
          <AgentSwitch id={agent.id} name={agent.name} enabled={agent.enabled} />
        </div>
        {agent.description && <p className="text-sm text-muted-foreground">{agent.description}</p>}
        <AgentOrigin agent={agent} />
        {agent.enabled && <AgentSettings agent={agent} projectId={projectId} projectName={projectName} />}
      </div>
    </div>
  );
}

/** What only matters while the agent is on: what it gets, its file access and its token. */
function AgentSettings({ agent, projectId, projectName }: AgentRowProps) {
  return (
    <>
      <p className="text-xs text-muted-foreground">{shareSummary(agent.share)}</p>
      {projectId && projectName ? (
        <FileAccessControls agent={agent} projectId={projectId} projectName={projectName} />
      ) : (
        <p className="text-xs text-muted-foreground">{policySummary(agent.files)}</p>
      )}
      {agent.takesToken && <TokenField agent={agent} />}
    </>
  );
}

/** Saves on Enter or blur; kept in ~/.muon/config.json, never settings.json. */
function TokenField({ agent }: { agent: ExternalAgentSummary }) {
  const [draft, setDraft] = useState("");
  const save = async () => {
    const token = draft.trim();
    if (!token) return;
    setDraft("");
    try {
      await api.setExternalAgentToken(agent.id, token);
      toast.success(`${agent.name} token saved`);
      reloadExternalAgents();
    } catch (err) {
      toast.error("Couldn't save the token", { description: String(err) });
    }
  };
  return (
    <Input
      type="password"
      autoComplete="off"
      spellCheck={false}
      aria-label={`${agent.name} token`}
      placeholder={agent.auth === "ready" ? "Paste a new token to replace it" : "Paste token"}
      value={draft}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={() => void save()}
      onKeyDown={(e) => {
        if (e.key === "Enter") void save();
        if (e.key === "Escape") setDraft("");
      }}
      data-consumes-escape={draft ? "" : undefined}
      className="mt-1 h-8 max-w-sm font-mono"
    />
  );
}

/** Files in one project: the access, and the "Always allow" globs, each removable. */
function FileAccessControls({ agent, projectId, projectName }: { agent: ExternalAgentSummary; projectId: string; projectName: string }) {
  const policy = agent.files;
  const save = (change: [FileAccess | null, string[]]) => void saveFilePolicy(projectId, agent.id, change);
  return (
    <div className="flex flex-col gap-1 text-xs text-muted-foreground">
      <label className="flex items-center gap-2">
        Files in {projectName}
        <select
          value={policy.access}
          onChange={(e) => save(withAccess(policy, e.target.value as FileAccess))}
          className="h-7 rounded-md border bg-transparent px-1.5 text-xs text-foreground"
        >
          {accessChoices(policy).map((access) => (
            <option key={access} value={access}>
              {ACCESS_LABEL[access]}
            </option>
          ))}
        </select>
      </label>
      {policy.access !== "never" &&
        policy.globs.map((glob) => (
          <div key={glob} className="flex items-center gap-2">
            <code className="font-mono">{glob}</code>
            <span>{policy.userGlobs.includes(glob) ? "always allowed" : `declared by ${agent.name}`}</span>
            {policy.userGlobs.includes(glob) && (
              <button type="button" onClick={() => save(withoutGlob(policy, glob))} className="hover:text-foreground">
                Remove
              </button>
            )}
          </div>
        ))}
    </div>
  );
}
