import { useState } from "react";
import { Segmented } from "@/components/Segmented";
import { ChangesPanel as Changes } from "@/features/inspector/ChangesPanel";
import { Git } from "@/features/git/GitPanel";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import { useAgents } from "@/store/agents-store";
import { useWorktreeVersion } from "@/store/disk-changes-store";
import { useActiveProject } from "../tabs-store";
import { useThreadFor } from "../use-active-thread";
import type { PanelProps } from "./types";

/** The two sections of one panel: the thread's changed files, or the project's branches. */
type Section = "changes" | "branches";

const SECTIONS: Record<Section, string> = { changes: "Changes", branches: "Branches" };

/**
 * One panel for the thread's work and the project's branches. A toggle picks which shows, so a
 * narrow sidebar stays readable: the thread's changed files and merge controls, or the project's
 * branches and their history.
 */
export function SourceControlPanel({ params }: PanelProps<"sourceControl">) {
  const rootId = useThreadFor(params.rootId);
  const projectId = params.projectId ?? useActiveProject();
  const title = useAgents((s) => (rootId ? (s.agents[rootId]?.info.title ?? "") : ""));
  const version = useWorktreeVersion(rootId);
  const [section, setSection] = useState<Section>(rootId ? "changes" : "branches");

  if (!rootId && !projectId) {
    return <PanelMessage>Open a thread or a project to see its source control.</PanelMessage>;
  }

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="min-h-0 flex-1">
        {section === "changes" && rootId && (
          <Changes key={rootId} agentId={rootId} title={title} version={version} turn={params.turn} header={<Segmented options={SECTIONS} value={section} onChange={setSection} />} />
        )}
        {section === "branches" && projectId && <Git key={projectId} projectId={projectId} />}
        {section === "changes" && !rootId && <PanelMessage>Open a thread to see its changes.</PanelMessage>}
        {section === "branches" && !projectId && <PanelMessage>Open a project to see its branches.</PanelMessage>}
      </div>
    </div>
  );
}