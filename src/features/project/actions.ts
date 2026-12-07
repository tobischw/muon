import { toast } from "sonner";
import { computerOf } from "@/features/multiplayer/people";
import { findModel } from "@/features/providers/model";
import { useRunners } from "@/features/runners/store";
import { api } from "@/lib/api";
import type { ProjectId } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import type { MemoryOp } from "./memory";
import { offersProjectModel, projectModel } from "./default-model";
import { withDock } from "@/features/workspace/dock-registry";
import { openAgent } from "@/features/workspace/open";
import { placePanel } from "@/features/workspace/placement";
import { useTabs } from "@/features/workspace/tabs-store";

/** Changes the project's memory as the user asked; resolves false (after a toast) if that failed. */
export async function changeMemory(projectId: ProjectId, op: MemoryOp): Promise<boolean> {
  try {
    if (op.op === "save") await api.saveMemory(projectId, op.scope, op.text, op.replaces);
    else await api.removeMemory(projectId, op.scope, op.text);
    return true;
  } catch (err) {
    toast.error("Couldn't change the project memory", { description: String(err) });
    return false;
  }
}

/** Starts a context agent that rebuilds the project's document, and follows it. */
export async function rebuildContext(projectId: ProjectId): Promise<void> {
  try {
    openAgent(await api.rebuildProjectContext(projectId));
  } catch (err) {
    toast.error("Couldn't rebuild the project context", { description: String(err) });
  }
}

/** Starts a context agent that updates the document from what changed since it was written. */
export async function updateContext(projectId: ProjectId): Promise<void> {
  try {
    const agentId = await api.updateProjectContext(projectId);
    if (agentId === null) toast("The project context is up to date");
  } catch (err) {
    toast.error("Couldn't update the project context", { description: String(err) });
  }
}

/**
 * After a thread's model changed from `previous` to `next`: asks whether new threads in its project
 * should use `next` too, unless they already do. Subagents take their thread's model. Not in a
 * project on someone else's computer: its model for new threads is its host's to set.
 */
export function offerProjectModel(projectId: ProjectId, previous: string, next: string): void {
  const computer = computerOf(projectId, useRunners.getState().list);
  if (computer && !computer.mine) return;
  const { projects, settings, models, setProjectModel } = useWorkspace.getState();
  const project = projects.find((p) => p.id === projectId);
  if (!project || !settings) return;
  if (!offersProjectModel(previous, next, projectModel(project, settings.defaults.model, models), models)) return;
  const label = findModel(models, next)?.label ?? next;
  toast(`Use ${label} for new threads in ${project.name}?`, {
    description: "Their subagents use it too.",
    duration: 10_000,
    action: {
      label: "Use",
      onClick: () =>
        void setProjectModel(projectId, next).catch((err) =>
          toast.error("Couldn't change the project's model", { description: String(err) }),
        ),
    },
  });
}

/** Shows the project's overview panel in its tab. */
export function openProjectOverview(projectId: ProjectId): void {
  const tabId = useTabs.getState().openProject(projectId);
  withDock(tabId, (dock) => placePanel(dock, { kind: "project" }));
}

/** Approves or denies one of the project's own MCP servers; the list refreshes from `mcpServersChanged`. */
export async function decideMcpServer(projectId: ProjectId, name: string, approved: boolean): Promise<void> {
  try {
    await api.setMcpServerApproval(projectId, name, approved);
  } catch (err) {
    toast.error(`Couldn't ${approved ? "approve" : "deny"} ${name}`, { description: String(err) });
  }
}

/** Approves or denies the hooks in one of the project's files, as written now. */
export async function decideProjectHooks(projectId: ProjectId, file: string, approved: boolean): Promise<void> {
  try {
    await api.setProjectHooksApproval(projectId, file, approved);
  } catch (err) {
    toast.error(`Couldn't ${approved ? "approve" : "deny"} the hooks in ${file}`, { description: String(err) });
  }
}
