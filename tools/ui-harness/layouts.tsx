// Layout profiles (features/layouts) on a project tab's dock, from fixtures, at /layouts.html. The
// selected thread has suggested the bundled Website profile while its dev server runs.
// `?step=menu` opens the thread group's panels menu, with the suggestion in it; `?step=applied`
// applies it; `?profile=<id>` applies another bundled profile (`game`, `backend`, `review`,
// `writing`, `agents`) instead. With no step, the dock is as it starts, the dot on its panels
// button. `?theme=dark` renders dark mode.
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { TitleBar } from "@/app/TitleBar";
import { Toaster } from "@/components/ui/sonner";
import { TooltipProvider } from "@/components/ui/tooltip";
import { useFolders } from "@/features/agents/folders-store";
import { useApplyThemes } from "@/features/extensions/contributions/color-theme";
import { useExtensions } from "@/features/extensions/store";
import { applyLayoutSpec } from "@/features/layouts/actions";
import { profileKey } from "@/features/layouts/offer";
import { usePreferences } from "@/features/preferences/store";
import { withDock } from "@/features/workspace/dock-registry";
import { projectTabId, useTabs, type TopTab } from "@/features/workspace/tabs-store";
import { Workspace } from "@/features/workspace/Workspace";
import type { LayoutProfileContribution, LayoutSuggestion, ProcessInfo, UiContributions } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import manifest from "../../src-tauri/resources/extensions/muon.layouts/muon-extension.json";
import "./harness.css";
import { AGENTS, FOLDERS, MODELS, PROJECT } from "./fixtures";
import { SETTING_SPECS } from "./settings";
import { responses } from "./tauri-stub";
import { EDITOR_THEMES, THEMES } from "./themes";

const params = new URLSearchParams(location.search);
const step = params.get("step");
const profileId = params.get("profile");
// Each shot starts from the default layout and with nothing passed on.
localStorage.clear();
const appearance = params.get("theme") === "dark" ? "dark" : "light";
if (appearance === "dark") document.documentElement.classList.add("dark");

const THREAD = "t-landing";
const tab: TopTab = { id: projectTabId(PROJECT), kind: "project", projectId: PROJECT };

const profiles: LayoutProfileContribution[] = manifest.contributes.layoutProfiles.map((p) => ({
  id: `${manifest.id}/${p.id}`,
  extensionId: manifest.id,
  title: p.title,
  description: p.description,
  spec: p.spec as LayoutProfileContribution["spec"],
  detectFiles: p.detect?.files ?? [],
}));

const suggestion: LayoutSuggestion = {
  id: "call_layout",
  profile: `${manifest.id}/website`,
  spec: null,
  title: "Website",
  reason: "The dev server is up on port 5173",
};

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

usePreferences.setState({
  prefs: {
    path: "/Users/dev/.muon/settings.json",
    text: "{}",
    values: { "workspace.activityBar": true, "appearance.theme": appearance, "workspace.layoutSuggestions": true },
    specs: SETTING_SPECS,
    problems: [],
  },
});
responses.list_changes = ["src/App.tsx", "src/landing/Hero.tsx"].map((path) => ({ path, status: "modified", additions: 12, deletions: 3 }));
responses.folders = FOLDERS;
// The browser panel's native page has nothing to show here; it stays blank.
for (const command of ["browser_open", "browser_place", "browser_navigate", "browser_close"]) responses[command] = null;
useFolders.setState({ byProject: { [PROJECT]: FOLDERS } });
useTabs.setState({ tabs: [tab], activeTabId: tab.id, activeAgent: { [tab.id]: THREAD } });
useWorkspace.setState({ models: MODELS, projects: [{ id: PROJECT, name: "muon", path: "/Users/dev/muon", isGit: true }] });
useAgents.setState({
  agents: { ...AGENTS, [THREAD]: { ...AGENTS[THREAD], layoutSuggestion: suggestion } },
  processes: { [server.id]: server },
  lastSeq: 1,
});
const contributions: UiContributions = {
  generation: 1,
  themes: THEMES,
  editorThemes: EDITOR_THEMES,
  commands: [],
  composerActions: [],
  taskListActions: [],
  statusItems: [],
  previews: [],
  panels: [],
  mains: [],
  presetSuggestions: [],
  layoutProfiles: profiles,
  layoutSuggestions: [`${manifest.id}/website`],
  granted: {},
};
// Answered too, for when the store refetches on following the project.
responses.extension_contributions = contributions;
useExtensions.setState({ projectId: PROJECT, contributions });

withDock(tab.id, () => {
  // After the dock has settled into its starting layout, as a click would come.
  setTimeout(() => {
    if (step === "menu") openOfferMenu();
    const profile = profiles.find((p) => p.id === `${manifest.id}/${profileId ?? "website"}`);
    if (step === "applied" && profile) applyLayoutSpec(tab.id, profile.spec, profile.title, profileKey(profile.id));
  }, 300);
});

/** Opens the panels menu that carries the dot, the way Radix expects a click to start. */
function openOfferMenu(): void {
  const trigger = document.querySelector('[data-testid="layout-offer-dot"]')?.closest("button");
  trigger?.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, button: 0, pointerType: "mouse" }));
}

/** Applies the theme tokens, as the app's extension runtime does. */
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
        <main className="min-h-0 flex-1">
          <Workspace tab={tab} shown />
        </main>
      </div>
      <Toaster position="bottom-right" />
    </TooltipProvider>
  </StrictMode>,
);
