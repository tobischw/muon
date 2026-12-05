import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import { Input } from "@/components/ui/input";
import { useExtensions } from "@/features/extensions/store";
import { browseContributions } from "@/features/extensions/view";
import { api } from "@/lib/api";
import type { AgentContact, ExternalAgentSummary, FileAccess } from "@/lib/protocol";
import { useSettingsSection } from "@/features/preferences/host";
import { cn, scrollBehavior } from "@/lib/utils";
import { useWorkspace } from "@/store/workspace";
import { AddExternalAgent } from "./AddExternalAgent";
import { AgentCardDetails } from "./AgentCardDetails";
import { AgentOrigin } from "./AgentOrigin";
import { AgentSwitch } from "./AgentSwitch";
import { CONTACT_CHOICES, CONTACT_LABEL, contactChoice, contactSummary } from "./agent-contact";
import { ALL_FILES, allowsAllFiles, withAllFiles } from "./allow-all";
import { AllowAllFilesDialog } from "./AllowAllFilesDialog";
import { saveFilePolicy } from "./file-policy";
import { ACCESS_LABEL, accessChoices, policySummary, withAccess, withoutGlob } from "./files";
import { ParticipantAvatar } from "./ParticipantAvatar";
import { saveContactPolicy } from "./save-contact";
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
        Add one by its URL, or as JSON in <span className="font-mono">~/.muon/agents/</span>. One that's off can't be
        mentioned; threads it's in keep their history.
      </p>
      {agents.length === 0 && <p className="py-2 text-sm text-muted-foreground">None yet.</p>}
      {agents.map((agent) => (
        <AgentRow key={agent.id} agent={agent} projectId={project?.id ?? null} projectName={project?.name ?? null} />
      ))}
      <AddExternalAgent />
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

function authLabel(agent: ExternalAgentSummary): string | null {
  if (agent.auth === "ready") return "Signed in";
  if (agent.auth === "missing") return `Needs ${agent.credential ?? "a token"}`;
  return null;
}

interface AgentRowProps {
  agent: ExternalAgentSummary;
  /** File access is set per project; without one, the row shows what the agent declares. */
  projectId: string | null;
  projectName: string | null;
}

function AgentRow({ agent, projectId, projectName }: AgentRowProps) {
  const { rowRef, highlighted } = useHighlight(agent.id);
  const auth = authLabel(agent);
  return (
    <div
      ref={rowRef}
      className={cn(
        "-mx-2 flex items-start gap-3 rounded-md border-b px-2 py-3 transition-colors duration-700 last:border-b-0",
        highlighted && "bg-accent",
      )}
    >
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
        {agent.enabled && <AgentCardDetails agent={agent} />}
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
        <>
          <FileAccessControls agent={agent} projectId={projectId} projectName={projectName} />
          <ContactControl agent={agent} projectId={projectId} projectName={projectName} />
        </>
      ) : (
        <>
          <p className="text-xs text-muted-foreground">{policySummary(agent.files)}</p>
          <p className="text-xs text-muted-foreground">{contactSummary(agent.agentInitiated)}</p>
        </>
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
      placeholder={agent.auth === "ready" ? "Paste a new one to replace it" : `Paste ${agent.credential ?? "token"}`}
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
  const [confirmAll, setConfirmAll] = useState(false);
  return (
    <div className="flex flex-col gap-1 text-xs text-muted-foreground">
      <label className="flex items-center gap-2">
        Files in {projectName}
        <select
          value={allowsAllFiles(policy) ? ALL_FILES_CHOICE : policy.access}
          onChange={(e) => {
            // "All files" asks first: it lets the agent read anything in the project without asking.
            if (e.target.value === ALL_FILES_CHOICE) setConfirmAll(true);
            else save(withAccess(policy, e.target.value as FileAccess));
          }}
          className="h-7 rounded-md border bg-transparent px-1.5 text-xs text-foreground"
        >
          {accessChoices(policy).map((access) => (
            <option key={access} value={access}>
              {ACCESS_LABEL[access]}
            </option>
          ))}
          <option value={ALL_FILES_CHOICE}>All files</option>
        </select>
      </label>
      <AllowAllFilesDialog
        open={confirmAll}
        agentName={agent.name}
        host={hostOf(agent.url)}
        projectName={projectName}
        onCancel={() => setConfirmAll(false)}
        onConfirm={() => {
          setConfirmAll(false);
          save(withAllFiles(policy));
        }}
      />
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

/** Whether the thread's agent may ask it on its own in one project (docs/external-agents.md §9). */
function ContactControl({ agent, projectId, projectName }: { agent: ExternalAgentSummary; projectId: string; projectName: string }) {
  const policy = agent.agentInitiated;
  return (
    <label className="flex items-center gap-2 text-xs text-muted-foreground">
      Agent can ask it in {projectName}
      <select
        value={policy.contact}
        onChange={(e) => void saveContactPolicy(projectId, agent.id, contactChoice(policy, e.target.value as AgentContact))}
        className="h-7 rounded-md border bg-transparent px-1.5 text-xs text-foreground"
      >
        {CONTACT_CHOICES.map((contact) => (
          <option key={contact} value={contact}>
            {CONTACT_LABEL[contact]}
          </option>
        ))}
      </select>
    </label>
  );
}

/** Scrolls this row into view and lights it briefly when Settings was opened for it. */
function useHighlight(id: string) {
  const rowRef = useRef<HTMLDivElement>(null);
  const request = useSettingsSection((s) => (s.highlight?.id === id ? s.highlight.n : 0));
  const [highlighted, setHighlighted] = useState(false);
  useEffect(() => {
    if (!request) return;
    rowRef.current?.scrollIntoView({ block: "center", behavior: scrollBehavior() });
    setHighlighted(true);
    const timer = setTimeout(() => setHighlighted(false), 1600);
    return () => clearTimeout(timer);
  }, [request]);
  return { rowRef, highlighted };
}

/** The select's value for "All files": allowed reads with `**`, not an access level of its own. */
const ALL_FILES_CHOICE = `all:${ALL_FILES}`;

/** The host part of an agent's URL, for the warning; the whole string when it doesn't parse. */
function hostOf(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}
