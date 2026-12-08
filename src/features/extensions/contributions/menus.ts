// Extension items in Muon's context menus (`contributes.menus`): which show for what was
// right-clicked, and what each runs for. Muon draws them; choosing one runs the extension's command
// with the target, never anything on its own. Pure; `menu-items.ts` makes them menu entries.
import type { AgentState } from "@/store/agents";
import type { CommandContribution, MenuContribution, MenuKind, UiContributions } from "@/lib/protocol";
import type { CommandTarget } from "./commands";
import { fileExt, whenHolds, type WhenContext } from "./when";

/** What a menu was opened on: the keys its `when` clauses see, and what the command runs for. */
export interface MenuTarget {
  context: WhenContext;
  run: CommandTarget;
}

export interface MenuEntry {
  item: MenuContribution;
  command: CommandContribution;
}

/** The items for `menu` whose `when`, and their command's, hold for the target. */
export function menuEntries(contributions: UiContributions | null, menu: MenuKind, context: WhenContext): MenuEntry[] {
  if (!contributions) return [];
  const commands = new Map(contributions.commands.map((c) => [c.id, c]));
  return contributions.menus.flatMap((item) => {
    const command = commands.get(item.command);
    if (item.menu !== menu || !command) return [];
    return whenHolds(item.when, context) && whenHolds(command.when, context) ? [{ item, command }] : [];
  });
}

/** The `thread.*` keys for an agent, and `project.shared`. */
export function threadContext(agent: AgentState, shared: boolean): WhenContext {
  return {
    "thread.hasBranch": agent.info.branch !== null,
    "thread.status": agent.status,
    "thread.archived": agent.archived,
    "project.shared": shared,
  };
}

/** A thread's menu: the command gets `{ agentId }` and acts on that thread. */
export function threadTarget(agent: AgentState, shared: boolean): MenuTarget {
  const { id, projectId } = agent.info;
  return { context: threadContext(agent, shared), run: { agentId: id, projectId, args: { agentId: id } } };
}

/** A worktree file's menu: `{ threadId, path }`, acting in that thread. */
export function fileTarget(agent: AgentState, path: string, folder: boolean, shared: boolean): MenuTarget {
  const { id, projectId } = agent.info;
  return {
    context: { ...threadContext(agent, shared), "file.ext": folder ? "" : fileExt(path), "file.isFolder": folder },
    run: { agentId: id, projectId, args: { threadId: id, path } },
  };
}

/** A dock tab's menu: `{ kind }`, plus the thread and file it shows, if any. */
export function tabTarget(kind: string, agent: AgentState | null, path: string | null, shared: boolean): MenuTarget {
  const thread = agent ? threadContext(agent, shared) : { "project.shared": shared };
  const args: CommandTarget["args"] = { kind };
  if (agent) args.agentId = agent.info.id;
  if (path !== null) args.path = path;
  return {
    context: { ...thread, "tab.kind": kind, ...(path !== null && { "file.ext": fileExt(path) }) },
    run: { agentId: agent?.info.id ?? null, projectId: agent?.info.projectId, args },
  };
}

/** A thread folder's menu: `{ projectId, folderId, name }`; a prompt starts a thread in the project. */
export function folderTarget(projectId: string, folderId: string, name: string, shared: boolean): MenuTarget {
  return { context: { "project.shared": shared }, run: { agentId: null, projectId, args: { projectId, folderId, name } } };
}
