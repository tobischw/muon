import { lazy, Suspense, useState } from "react";
import { Pencil, RefreshCcwDot, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useNow } from "@/hooks/use-now";
import type { AgentId, ProjectContext, ProjectId } from "@/lib/protocol";
import { isActive } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import { formatRelative } from "@/lib/format";
import { Loaded } from "@/features/artifacts/Loaded";
import { Markdown } from "@/features/chat/items/Markdown";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import { openAgent } from "@/features/workspace/open";
import { useAuthor, useComputer, useRole } from "@/features/multiplayer/use-people";
import { rebuildContext, updateContext } from "./actions";
import { ContextBuildCard } from "./build/ContextBuildCard";
import { updateReason, writerName } from "./context-byline";
import { DraftView } from "./build/DraftView";
import { MemorySection } from "./MemorySection";
import { projectAccess, type ProjectAccess } from "./project-access";
import { ProjectHeader } from "./ProjectHeader";
import { ProjectScreenshots } from "./ProjectScreenshots";
import { ToolsAndHooks } from "./ToolsAndHooks";
import { useContextBuild } from "./use-context-build";
import { useProjectContext } from "./use-project-context";

const ContextEditor = lazy(() => import("./ContextEditor"));

/**
 * The project at a glance, what agents remember about it, and the context document every agent
 * starts with. In a project someone shares with you, both come from its host.
 */
export function ProjectOverview({ projectId }: { projectId: ProjectId }) {
  const project = useWorkspace((s) => s.projects.find((p) => p.id === projectId));
  const { load, save } = useProjectContext(projectId);
  const access = projectAccess(useComputer(projectId), useRole(projectId));
  const [editing, setEditing] = useState(false);
  if (!project) return <PanelMessage>This project is no longer open.</PanelMessage>;

  return (
    <div className="flex h-full min-h-0 flex-col">
      <ProjectHeader project={project} />
      <ToolsAndHooks projectId={projectId} />
      <ProjectScreenshots projectId={projectId} />
      <MemorySection projectId={projectId} access={access} />
      <Loaded load={load} failed="Couldn't read the project context.">
        {(context) =>
          editing ? (
            <Suspense fallback={<PanelMessage>Loading editor…</PanelMessage>}>
              <ContextEditor initial={context?.text ?? ""} onSave={save} onClose={() => setEditing(false)} />
            </Suspense>
          ) : (
            <ContextDocument projectId={projectId} context={context} access={access} onEdit={() => setEditing(true)} />
          )
        }
      </Loaded>
    </div>
  );
}

interface ContextDocumentProps {
  projectId: ProjectId;
  context: ProjectContext | null;
  access: ProjectAccess;
  onEdit: () => void;
}

/** The document, or the draft replacing it while a context agent writes, under the build's progress. */
function ContextDocument({ projectId, context, access, onEdit }: ContextDocumentProps) {
  const { build, dismiss } = useContextBuild(projectId, context);
  const building = build !== null && isActive(build.agent.status);
  const draft = build?.card === "building" && build.progress.phase !== "exploring" ? build.progress.draft : null;

  return (
    <>
      {build && <ContextBuildCard build={build} access={access} onDismiss={dismiss} />}
      <div className="flex h-9 shrink-0 items-center gap-1 border-b px-4 text-xs text-muted-foreground">
        {draft !== null ? (
          <DraftLabel replacing={context !== null} />
        ) : context ? (
          <Byline projectId={projectId} context={context} />
        ) : (
          <span>Project context</span>
        )}
        <span className="flex-1" />
        {access.editContext && (
          <Button
            size="xs"
            variant="ghost"
            disabled={building}
            title={building ? "Available once the build is done" : undefined}
            onClick={onEdit}
          >
            <Pencil />
            Edit
          </Button>
        )}
        {context && access.buildContext && (
          <>
            <Button size="xs" variant="ghost" disabled={building} onClick={() => void updateContext(projectId)}>
              <RefreshCcwDot />
              Update now
            </Button>
            <Button size="xs" variant="ghost" disabled={building} onClick={() => void rebuildContext(projectId)}>
              <RefreshCw />
              Rebuild
            </Button>
          </>
        )}
      </div>
      {draft !== null ? (
        <DraftView text={draft} />
      ) : (
        <div className="min-h-0 flex-1 overflow-y-auto">
          {context ? (
            <div className="px-4 py-3 [&_.markdown]:text-sm">
              <Markdown text={context.text} />
            </div>
          ) : building ? (
            <p className="px-4 py-4 text-sm text-muted-foreground">The document appears here as the agent writes it.</p>
          ) : (
            !build && <EmptyContext onBuild={access.buildContext ? () => void rebuildContext(projectId) : null} />
          )}
        </div>
      )}
    </>
  );
}

function DraftLabel({ replacing }: { replacing: boolean }) {
  return (
    <span className="flex min-w-0 items-center gap-2">
      <span className="shrink-0 rounded border px-1.5 text-[11px] leading-4 font-medium text-foreground">Draft</span>
      <span className="truncate">{replacing ? "Replaces the current document when saved" : "Saved when the agent is done"}</span>
    </span>
  );
}

function Byline({ projectId, context }: { projectId: ProjectId; context: ProjectContext }) {
  const now = useNow(true);
  const reason = updateReason(context, now);
  if (reason) {
    return (
      <span className="min-w-0 truncate">
        {reason.map((part, i) =>
          part.code ? (
            <code key={i} className="font-mono text-[11px] text-foreground/80">
              {part.text}
            </code>
          ) : (
            <span key={i}>{part.text}</span>
          ),
        )}
      </span>
    );
  }
  return (
    <span className="min-w-0 truncate">
      Updated {formatRelative(context.updatedAt, now)} · by{" "}
      {context.agentId ? <AgentLink agentId={context.agentId} /> : <Writer projectId={projectId} by={context.by} />}
    </span>
  );
}

/** Whoever wrote the document by hand: you, or someone in a shared project. */
function Writer({ projectId, by }: { projectId: ProjectId; by: string | undefined }) {
  return <>{writerName(useAuthor(projectId, by))}</>;
}

function AgentLink({ agentId }: { agentId: AgentId }) {
  const title = useAgents((s) => s.agents[agentId]?.info.title);
  if (!title) return <>an agent</>;
  return (
    <button type="button" onClick={() => openAgent(agentId)} className="hover:text-foreground hover:underline">
      {title}
    </button>
  );
}

/** `onBuild` is null where you can't start a build: in a project someone shares with you. */
function EmptyContext({ onBuild }: { onBuild: (() => void) | null }) {
  return (
    <div className="flex flex-col items-start gap-3 px-4 py-4 text-sm text-muted-foreground">
      <p>No project context yet.</p>
      {onBuild && (
        <Button size="sm" variant="outline" onClick={onBuild}>
          Build context
        </Button>
      )}
    </div>
  );
}
