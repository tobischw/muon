// The harness page: the threads sidebar beside a thread's Done banner and subagent cards, from
// fixtures. `?theme=dark` renders dark mode; `?select=<agent id>` selects another row;
// `?hover=<thread id>` shows that thread's hover card open (hovering is hard in headless Chrome).
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { TooltipProvider } from "@/components/ui/tooltip";
import { DoneBanner } from "@/features/chat/DoneBanner";
import { SubagentCard } from "@/features/chat/items/SubagentCard";
import { useFolders } from "@/features/agents/folders-store";
import { ThreadCard } from "@/features/agents/ThreadCard";
import { useTabs, projectTabId } from "@/features/workspace/tabs-store";
import { ThreadsPanel } from "@/features/workspace/panels/ThreadsPanel";
import { useAgents } from "@/store/agents-store";
import { useWorkspace } from "@/store/workspace";
import "./harness.css";
import { AGENTS, CARD_AGENTS, FOLDERS, MODELS, PROJECT, SELECTED } from "./fixtures";
import { PRICED_MODELS, withStats } from "./thread-stats";

const params = new URLSearchParams(location.search);
if (params.get("theme") === "dark") document.documentElement.classList.add("dark");
const hover = params.get("hover");

const tab = projectTabId(PROJECT);
useTabs.setState({ tabs: [{ id: tab, kind: "project", projectId: PROJECT }], activeTabId: tab, activeAgent: { [tab]: params.get("select") ?? SELECTED } });
useWorkspace.setState({ models: hover ? PRICED_MODELS : MODELS, projects: [{ id: PROJECT, name: "muon", path: "/Users/dev/muon", isGit: true }] });
useFolders.setState({ byProject: { [PROJECT]: FOLDERS } });
useAgents.setState({ agents: hover ? withStats(AGENTS, hover) : AGENTS, lastSeq: 1 });

function Harness() {
  return (
    <TooltipProvider>
      <div className="flex h-full gap-px bg-border">
        <aside className="h-full w-[300px] shrink-0 bg-background">
          <ThreadsPanel />
        </aside>
        <section className="flex h-full min-w-0 flex-1 flex-col bg-background">
          {hover ? (
            <div className="p-6">
              <ThreadCard agentId={hover} />
            </div>
          ) : (
            <>
              <DoneBanner rootId="d-1" />
              <div className="flex flex-col gap-3 p-6">
                {CARD_AGENTS.map((id) => (
                  <SubagentCard key={id} agentId={id} fallbackTitle="Subagent" run={1} />
                ))}
              </div>
            </>
          )}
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
