import { useRef } from "react";
import { DiffControls } from "@/features/diffs/DiffControls";
import { DiffPane } from "@/features/diffs/DiffPane";
import { useDiffLayout } from "@/features/diffs/use-diff-layout";
import { useDiffVersions } from "@/features/diffs/use-diff-versions";
import { FileChatButtons } from "@/features/file-chat/FileChatButtons";
import { FocusBar, type FocusView } from "@/features/file-chat/FocusBar";
import type { DiffNavigator } from "@/features/inspector/monaco/DiffView";
import { FilePreview } from "@/features/preview/FilePreview";
import { useFadeOnChange } from "@/hooks/use-fade-on-change";
import { selectIsFocusFile } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { useFileVersion } from "@/store/disk-changes-store";
import type { PanelProps } from "./types";

/** A worktree file. While a conversation is about it, File | Changes switches to its live diff. */
export function FilePanel({ params, api }: PanelProps<"file">) {
  const threadId = useAgents((s) => s.agents[params.agentId]?.info.rootId ?? params.agentId);
  const version = useFileVersion(threadId, params.path);
  const focused = useAgents((s) => selectIsFocusFile(s, threadId, params.path));
  // A preview panel reused for another file fades to it, like a tab switch.
  const ref = useFadeOnChange<HTMLDivElement>(`${params.agentId}\0${params.path}`);
  const preview = (
    <FilePreview
      agentId={params.agentId}
      path={params.path}
      ephemeral={false}
      version={version}
      target={params.target ?? null}
      actions={<FileChatButtons agentId={params.agentId} path={params.path} />}
    />
  );
  if (!focused) {
    return (
      <div ref={ref} className="h-full">
        {preview}
      </div>
    );
  }

  const view: FocusView = params.view ?? "file";
  const setView = (next: FocusView) => api.updateParameters({ ...params, view: next === "changes" ? "changes" : undefined });
  return (
    <div ref={ref} className="flex h-full min-h-0 flex-col">
      {view === "changes" ? (
        <FileChanges agentId={params.agentId} threadId={threadId} path={params.path} onViewChange={setView} />
      ) : (
        <>
          <FocusBar threadId={threadId} path={params.path} view="file" onViewChange={setView} />
          <div className="min-h-0 flex-1">{preview}</div>
        </>
      )}
    </div>
  );
}

interface FileChangesProps {
  agentId: string;
  threadId: string;
  path: string;
  onViewChange: (view: FocusView) => void;
}

/** The file against where its thread started, updating as agents edit it. */
function FileChanges({ agentId, threadId, path, onViewChange }: FileChangesProps) {
  const load = useDiffVersions(agentId, path);
  const [sideBySide, toggleLayout] = useDiffLayout();
  const navigator = useRef<DiffNavigator>(null);
  return (
    <>
      <FocusBar threadId={threadId} path={path} view="changes" onViewChange={onViewChange}>
        <DiffControls navigator={navigator} sideBySide={sideBySide} onToggleLayout={toggleLayout} />
      </FocusBar>
      <div className="min-h-0 flex-1">
        <DiffPane load={load} sideBySide={sideBySide} navigator={navigator} />
      </div>
    </>
  );
}
