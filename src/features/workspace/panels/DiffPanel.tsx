import { useRef } from "react";
import { DiffControls } from "@/features/diffs/DiffControls";
import { DiffHeader } from "@/features/diffs/DiffHeader";
import { DiffPane } from "@/features/diffs/DiffPane";
import { diffSourceLabel } from "@/features/diffs/source";
import { useDiffLayout } from "@/features/diffs/use-diff-layout";
import { useDiffVersions } from "@/features/diffs/use-diff-versions";
import type { DiffNavigator } from "@/features/inspector/monaco/DiffView";
import { useAgents } from "@/store/agents-store";
import type { PanelProps } from "./types";

/** One file's change in the Monaco diff editor: the thread's so far, one turn's, or one step's. */
export function DiffPanel({ params }: PanelProps<"diff">) {
  const { agentId, path, source } = params;
  const load = useDiffVersions(agentId, path, source);
  const [sideBySide, toggleLayout] = useDiffLayout();
  const navigator = useRef<DiffNavigator>(null);
  const label = diffSourceLabel(source);
  const threadId = useAgents((s) => s.agents[agentId]?.info.rootId ?? agentId);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <DiffHeader path={path} threadId={threadId} label={label[0].toUpperCase() + label.slice(1)}>
        <DiffControls navigator={navigator} sideBySide={sideBySide} onToggleLayout={toggleLayout} />
      </DiffHeader>
      <div className="min-h-0 flex-1">
        <DiffPane load={load} sideBySide={sideBySide} navigator={navigator} />
      </div>
    </div>
  );
}
