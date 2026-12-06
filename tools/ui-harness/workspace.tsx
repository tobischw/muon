// A project tab's whole dock from fixtures, under the title bar and its project tabs, at
// /workspace.html, with the activity bar on: the sidebar on Threads, beside the selected thread. `?theme=dark` renders dark mode; `?view=files`
// clicks Files in the bar, `?view=collapsed` clicks the shown Threads, hiding the sidebar, and
// `?view=mixed` puts a waiting thread and a file in the sidebar and opens Search outside it;
// `?view=overview`, `diff`, `interactive` and `external` set up the threads the README shows (see
// scenes.ts). `?settings=Providers` opens Settings at that section instead of the project.
// `?extensions=1` opens the Extensions tab instead; `?extensions=safe` shows it in safe mode.
// `?migrate=1` starts with the bar off (today's layout) and turns it on, to see an old layout
// adopted.
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { TitleBar } from "@/app/TitleBar";
import { TooltipProvider } from "@/components/ui/tooltip";
import { useFolders } from "@/features/agents/folders-store";
import { useApplyThemes } from "@/features/extensions/contributions/color-theme";
import { useExtensions } from "@/features/extensions/store";
import { ExtensionsPage } from "@/features/extensions";
import { PreferencesPage } from "@/features/preferences";
import { useSettingsSection } from "@/features/preferences/host";
import { usePreferences } from "@/features/preferences/store";
import { withDock } from "@/features/workspace/dock-registry";
import { EXTENSIONS_TAB_ID, projectTabId, SETTINGS_TAB_ID, useTabs, type TopTab } from "@/features/workspace/tabs-store";
import { Workspace } from "@/features/workspace/Workspace";
import type { ChangedFile, PanelContribution, ProcessInfo, UiContributions } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import "./harness.css";
import { AGENTS, FOLDERS, MODELS, PROJECT } from "./fixtures";
import { stubExtensions } from "./extensions";
import { applyView, viewThread } from "./scenes";
import { SETTING_SPECS, stubSettings } from "./settings";
import { responses } from "./tauri-stub";
import { EDITOR_THEMES, THEMES } from "./themes";

const params = new URLSearchParams(location.search);
// Each shot starts from the default layout, not the one the previous shot saved.
localStorage.clear();
if (params.get("theme") === "dark") document.documentElement.classList.add("dark");

const THREAD = viewThread(params.get("view"));
const tab: TopTab = { id: projectTabId(PROJECT), kind: "project", projectId: PROJECT };
const appearance = params.get("theme") === "dark" ? "dark" : "light";
const setActivityBar = (on: boolean) =>
  usePreferences.setState({
    prefs: {
      path: "/Users/dev/.muon/settings.json",
      text: "{}",
      values: { "workspace.activityBar": on, "appearance.theme": appearance },
      specs: SETTING_SPECS,
      problems: [],
    },
  });

const changed: ChangedFile[] = ["src/App.tsx", "src/landing/Hero.tsx", "site/index.html"].map((path) => ({ path, status: "modified", additions: 12, deletions: 3 }));
responses.list_changes = changed;

const server: ProcessInfo = {
  id: "p-dev",
  agentId: "t-landing",
  threadId: "t-landing",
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
const settings = params.get("settings");
if (settings) {
  stubSettings();
  useSettingsSection.setState({ section: settings });
}
const extensions = params.get("extensions");
if (extensions) stubExtensions(extensions === "safe");
useTabs.setState({
  tabs: [tab, site, { id: SETTINGS_TAB_ID, kind: "settings" }, { id: EXTENSIONS_TAB_ID, kind: "extensions" }],
  activeTabId: settings ? SETTINGS_TAB_ID : extensions ? EXTENSIONS_TAB_ID : tab.id,
  activeAgent: { [tab.id]: THREAD },
});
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
  themes: THEMES,
  editorThemes: EDITOR_THEMES,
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

const page = settings ? <PreferencesPage /> : extensions ? <ExtensionsPage /> : <Workspace tab={tab} shown />;

withDock(tab.id, (api) => {
  if (params.get("migrate") === "1") setTimeout(() => setActivityBar(true), 300);
  applyView(api, params.get("view"), THREAD);
});

/** Applies the theme tokens and Monaco's theme, as the app's extension runtime does. */
function Themes() {
  useApplyThemes();
  return null;
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Themes />
    <TooltipProvider>
      <div className="flex h-full flex-col">
        <TitleBar />
        <main className="min-h-0 flex-1">{page}</main>
      </div>
    </TooltipProvider>
  </StrictMode>,
);
