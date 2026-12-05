// A project tab's whole dock from fixtures, under the title bar and its project tabs, at
// /workspace.html, with the activity bar on: the sidebar on Threads, beside the selected thread. `?theme=dark` renders dark mode; `?view=files`
// clicks Files in the bar, `?view=collapsed` clicks the shown Threads, hiding the sidebar, and
// `?view=mixed` puts a waiting thread and a file in the sidebar and opens Search outside it.
// `?migrate=1` starts with the bar off (today's layout) and turns it on, to see an old layout
// adopted.
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { TitleBar } from "@/app/TitleBar";
import { TooltipProvider } from "@/components/ui/tooltip";
import { useFolders } from "@/features/agents/folders-store";
import { useExtensions } from "@/features/extensions/store";
import { usePreferences } from "@/features/preferences/store";
import { withDock } from "@/features/workspace/dock-registry";
import { placePanel } from "@/features/workspace/placement";
import { clickView, showView } from "@/features/workspace/sidebar/sidebar-group";
import { projectTabId, SETTINGS_TAB_ID, useTabs, type TopTab } from "@/features/workspace/tabs-store";
import { Workspace } from "@/features/workspace/Workspace";
import type { ChangedFile, PanelContribution, ProcessInfo, UiContributions } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import "./harness.css";
import { AGENTS, FOLDERS, MODELS, PROJECT } from "./fixtures";
import { responses } from "./tauri-stub";

const params = new URLSearchParams(location.search);
// Each shot starts from the default layout, not the one the previous shot saved.
localStorage.clear();
if (params.get("theme") === "dark") document.documentElement.classList.add("dark");

const THREAD = "t-landing";
const tab: TopTab = { id: projectTabId(PROJECT), kind: "project", projectId: PROJECT };
const setActivityBar = (on: boolean) =>
  usePreferences.setState({ prefs: { path: "", text: "", values: { "workspace.activityBar": on }, specs: [], problems: [] } });

const changed: ChangedFile[] = ["src/App.tsx", "src/landing/Hero.tsx", "site/index.html"].map((path) => ({ path, status: "modified", additions: 12, deletions: 3 }));
responses.list_changes = changed;

const server: ProcessInfo = {
  id: "p-dev",
  agentId: THREAD,
  threadId: THREAD,
  callId: null,
  command: "pnpm dev",
  cwd: "/Users/dev/muon",
  background: true,
  pid: 4242,
  startedAt: Date.now() - 60_000,
  endedAt: null,
  status: { state: "running" },
  ports: [5173],
};

const pullRequest: PanelContribution = {
  extensionId: "muon.pr-helper",
  id: "pr",
  title: "Pull request",
  icon: "lucide:git-pull-request",
  entry: "muon-ext://muon.pr-helper/panel.html",
  scope: "thread",
  placement: "sidebar",
};

setActivityBar(params.get("migrate") !== "1");
const site: TopTab = { id: projectTabId("site"), kind: "project", projectId: "site" };
useTabs.setState({ tabs: [tab, site, { id: SETTINGS_TAB_ID, kind: "settings" }], activeTabId: tab.id, activeAgent: { [tab.id]: THREAD } });
useWorkspace.setState({
  models: MODELS,
  projects: [
    { id: PROJECT, name: "muon", path: "/Users/dev/muon", isGit: true },
    { id: "site", name: "site", path: "/Users/dev/site", isGit: true },
  ],
});
useFolders.setState({ byProject: { [PROJECT]: FOLDERS } });
useAgents.setState({ agents: AGENTS, processes: { [server.id]: server }, lastSeq: 1 });
const contributions: UiContributions = {
  generation: 1,
  themes: [],
  editorThemes: [],
  commands: [],
  composerActions: [],
  taskListActions: [],
  statusItems: [],
  previews: [],
  panels: [pullRequest],
  mains: [],
  presetSuggestions: [],
  granted: {},
};
useExtensions.setState({ contributions });

withDock(tab.id, (api) => {
  if (params.get("migrate") === "1") setTimeout(() => setActivityBar(true), 300);
  const view = params.get("view");
  if (view === "files") clickView(api, { kind: "fileTree" });
  if (view === "collapsed") clickView(api, { kind: "threads" });
  if (view === "mixed") {
    placePanel(api, { kind: "search" }, { position: { direction: "right" } });
    showView(api, { kind: "file", agentId: THREAD, path: "src/landing/Hero.tsx" });
    showView(api, { kind: "agent", agentId: "t-flaky" });
  }
});

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <TooltipProvider>
      <div className="flex h-full flex-col">
        <TitleBar />
        <main className="min-h-0 flex-1">
          <Workspace tab={tab} shown />
        </main>
      </div>
    </TooltipProvider>
  </StrictMode>,
);
