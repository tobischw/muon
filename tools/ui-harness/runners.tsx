// Remote runners from fixtures, at /runners.html: the sidebar with remote threads, Settings →
// Runners, a new thread's runner picker, and a remote thread whose runner is down.
// `?theme=dark` renders dark mode; `?add=1` opens the Add runner form.
import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { TooltipProvider } from "@/components/ui/tooltip";
import { Composer } from "@/features/chat/Composer";
import { RunnerLabel } from "@/features/runners/RunnerBadges";
import { RunnerNotice } from "@/features/runners/RunnerNotice";
import { RunnerPicker } from "@/features/runners/RunnerPicker";
import { sendBlocked } from "@/features/runners/runners";
import { RunnersSection } from "@/features/runners/RunnersSection";
import { useRunners } from "@/features/runners/store";
import { useFolders } from "@/features/agents/folders-store";
import { useTabs, projectTabId } from "@/features/workspace/tabs-store";
import { ThreadsPanel } from "@/features/workspace/panels/ThreadsPanel";
import type { RunnerSummary } from "@/lib/protocol";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import "./harness.css";
import { AGENTS, FOLDERS, MODELS, PROJECT, SELECTED } from "./fixtures";

const params = new URLSearchParams(location.search);
if (params.get("theme") === "dark") document.documentElement.classList.add("dark");

const RUNNERS: RunnerSummary[] = [
  { id: "local", name: "This computer", url: "", local: true, isDefault: false, state: "connected" },
  { id: "r_studio", name: "Studio", url: "http://127.0.0.1:7390", local: false, isDefault: true, state: "connected" },
  { id: "r_box", name: "Build box", url: "https://box.tail1234.ts.net", local: false, isDefault: false, state: "unreachable", error: "connection refused" },
];
useRunners.setState({ list: RUNNERS, loaded: true });

const onRunner = (id: string, runner: string) => ({ ...AGENTS[id], info: { ...AGENTS[id].info, runner } });
const agents = { ...AGENTS, "t-flaky": onRunner("t-flaky", "r_studio"), "t-tickets": onRunner("t-tickets", "r_box") };

const tab = projectTabId(PROJECT);
useTabs.setState({ tabs: [{ id: tab, kind: "project", projectId: PROJECT }], activeTabId: tab, activeAgent: { [tab]: SELECTED } });
useWorkspace.setState({ models: MODELS, projects: [{ id: PROJECT, name: "muon", path: "/Users/dev/muon", isGit: true }] });
useFolders.setState({ byProject: { [PROJECT]: FOLDERS } });
useAgents.setState({ agents, lastSeq: 1 });

const options = { model: MODELS[0].id, effort: "high" as const, mode: "fullAuto" as const };

function Harness() {
  const [target, setTarget] = useState("r_studio");
  // The settings section reloads the list on mount; the harness has no engine, so put it back.
  useEffect(() => useRunners.setState({ list: RUNNERS, loaded: true }), []);
  useEffect(() => {
    if (params.get("add")) (document.querySelector("button.self-start") as HTMLButtonElement | null)?.click();
  }, []);
  return (
    <TooltipProvider>
      <div className="flex h-full gap-px bg-border">
        <aside className="h-full w-[300px] shrink-0 bg-background">
          <ThreadsPanel />
        </aside>
        <section className="flex h-full min-w-0 flex-1 flex-col gap-6 overflow-y-auto bg-background py-6">
          <div className="mx-auto w-full max-w-3xl pr-6">
            <h2 className="pb-1 pl-5 text-lg font-semibold tracking-tight">Runners</h2>
            <RunnersSection />
          </div>
          <Composer
            options={options}
            onOptionsChange={() => {}}
            onSend={async () => {}}
            placeholder="Describe a task"
            draft="Run the full migration overnight"
            runner={<RunnerPicker value={target} onChange={setTarget} />}
          />
          <div>
            <RunnerNotice runnerId="r_box" />
            <Composer
              options={options}
              onOptionsChange={() => {}}
              onSend={async () => {}}
              placeholder="Reply"
              draft="How far did it get?"
              runner={<RunnerLabel runnerId="r_box" />}
              blocked={sendBlocked(RUNNERS[2])}
            />
          </div>
        </section>
      </div>
    </TooltipProvider>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Harness />
  </StrictMode>,
);
