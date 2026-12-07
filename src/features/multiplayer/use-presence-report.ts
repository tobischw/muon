// Tells hosts where this person is looking (docs/multiplayer/protocol.md §7): sent when it changes,
// at most ten times a second, and again every 20 seconds, so hosts keep this person as here. Away
// from the window, it's idle. Quiet unless a project is shared. The main window reports for the
// app; pop-out windows don't.
import { useEffect, useRef } from "react";
import { useRunners } from "@/features/runners/store";
import { isMainWindow } from "@/features/popout/window-mode";
import { useActiveProject, useSelectedAgentId, useTabs } from "@/features/workspace/tabs-store";
import { api } from "@/lib/api";
import type { AgentId } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { computerOf } from "./people";
import { HEARTBEAT_MS, IDLE, presenceReport, REPORT_DEBOUNCE_MS, type Report } from "./presence-report";
import { useActivity } from "./presence-store";
import { useMultiplayerEnabled } from "./use-people";
import { useWindowFocused } from "./use-presence";

const rootOf = (agentId: AgentId) => useAgents.getState().agents[agentId]?.info.rootId ?? agentId;

function send(report: Report): void {
  void api.reportPresence(report.view, report.focus, report.typing).catch(() => {});
}

export function usePresenceReport(): void {
  const enabled = useMultiplayerEnabled();
  const anyShared = useRunners((s) => s.list.some((r) => (r.projects?.length ?? 0) > 0));
  const activeProject = useActiveProject();
  const shared = useRunners((s) => activeProject !== null && computerOf(activeProject, s.list) !== null);
  const selected = useSelectedAgentId();
  const tabId = useTabs((s) => s.activeTabId);
  const panel = useActivity((s) => (tabId ? s.panels[tabId] : undefined));
  const typing = useActivity((s) => s.typing);
  const spot = useActivity((s) => s.spot);
  const focused = useWindowFocused();
  const on = enabled && anyShared && isMainWindow();

  const looking = { project: shared ? activeProject : null, thread: selected ? rootOf(selected) : null, panel: panel ?? null, rootOf, spot };
  const key = JSON.stringify(presenceReport(looking, focused, typing));
  const sent = useRef(JSON.stringify(IDLE));

  useEffect(() => {
    if (!on || key === sent.current) return;
    const timer = setTimeout(() => {
      sent.current = key;
      send(JSON.parse(key) as Report);
    }, REPORT_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [on, key]);

  // Idle too: a host forgets a device it hasn't heard from in 30 seconds.
  useEffect(() => {
    if (!on) return;
    const timer = setInterval(() => send(JSON.parse(sent.current) as Report), HEARTBEAT_MS);
    return () => clearInterval(timer);
  }, [on]);
}
