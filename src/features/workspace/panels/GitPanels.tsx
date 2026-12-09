import { useRef } from "react";
import { DiffControls } from "@/features/diffs/DiffControls";
import { DiffHeader } from "@/features/diffs/DiffHeader";
import { DiffPane } from "@/features/diffs/DiffPane";
import { useDiffLayout } from "@/features/diffs/use-diff-layout";
import type { DiffNavigator } from "@/features/inspector/monaco/DiffView";
import { useLoad } from "@/hooks/use-load";
import { api } from "@/lib/api";
import type { PanelProps } from "./types";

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