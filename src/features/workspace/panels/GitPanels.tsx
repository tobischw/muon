import { useRef } from "react";
import { DiffControls } from "@/features/diffs/DiffControls";
import { DiffHeader } from "@/features/diffs/DiffHeader";
import { DiffPane } from "@/features/diffs/DiffPane";
import { useDiffLayout } from "@/features/diffs/use-diff-layout";
import { Git } from "@/features/git/GitPanel";
import { PanelMessage } from "@/features/inspector/PanelMessage";
import type { DiffNavigator } from "@/features/inspector/monaco/DiffView";
import { useLoad } from "@/hooks/use-load";
import { api } from "@/lib/api";
import { useActiveProject } from "../tabs-store";
import type { PanelProps } from "./types";

export function GitPanel({ params }: PanelProps<"git">) {
  const active = useActiveProject();
  const projectId = params.projectId ?? active;
  if (!projectId) return <PanelMessage>Open a project to see its branches.</PanelMessage>;
  return <Git key={projectId} projectId={projectId} />;
}

/** One file between two commits, in the same diff editor as a thread's changes. */
export function GitDiffPanel({ params }: PanelProps<"gitDiff">) {
  const { projectId, path, from, to, label } = params;
  const load = useLoad(`${projectId}\0${from ?? ""}\0${to}\0${path}`, () => api.gitFileVersions(projectId, from ?? null, to, path));
  const [sideBySide, toggleLayout] = useDiffLayout();
  const navigator = useRef<DiffNavigator>(null);
  return (
    <div className="flex h-full min-h-0 flex-col">
      <DiffHeader path={path} label={label}>
        <DiffControls navigator={navigator} sideBySide={sideBySide} onToggleLayout={toggleLayout} />
      </DiffHeader>
      <div className="min-h-0 flex-1">
        <DiffPane load={load} sideBySide={sideBySide} navigator={navigator} />
      </div>
    </div>
  );
}
