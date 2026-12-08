import { useState } from "react";
import { NEW_PROJECT_ATTACH_KEY } from "@/features/projects/attach-key";
import { NewProjectComposer } from "@/features/projects/NewProjectComposer";
import { newThreadMentions } from "@/features/external/composer-mentions";
import { useMentionableAgents } from "@/features/external/store";
import { showFileChanges } from "@/features/file-chat/actions";
import { newThreadOptions } from "@/features/project/default-model";
import { api } from "@/lib/api";
import type { AgentId, AttachmentUpload, ProjectId, RunnerId } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import { recordModelUse } from "@/features/providers";
import { RunnerPicker } from "@/features/runners/RunnerPicker";
import { defaultRunnerId } from "@/features/runners/runners";
import { useRunners } from "@/features/runners/store";
import { useOfferedSkills } from "@/features/skills/use-slash-menu";
import { useSlashCommands } from "@/features/extensions/contributions/use-slash-commands";
import { FileDropZone } from "./attachments/FileDropZone";
import { newThreadKey } from "./attachments/store";
import { Composer } from "./Composer";
import { useDrafts } from "./drafts-store";
import type { SendAction } from "./send-mode";
import { TargetToggle } from "./TargetToggle";
import { scheduleThread } from "@/features/schedule/actions";
import { emptyDraft } from "@/features/schedule/picker";
import { ScheduleButton } from "@/features/schedule/ScheduleButton";
import { ScheduleDialog } from "@/features/schedule/ScheduleDialog";

interface NewThreadViewProps {
  projectId: ProjectId;
  /** Whether the composer starts a new project instead of a thread here. */
  newProject: boolean;
  onNewProjectChange: (newProject: boolean) => void;
  onCreated: (agentId: AgentId) => void;
  /** Runs once a new project exists, just before its tab opens. */
  onProjectCreated: () => void;
}

/** A composer that starts a new thread in the project, or a new project altogether. */
export function NewThreadView({ projectId, newProject, onNewProjectChange, onCreated, onProjectCreated }: NewThreadViewProps) {
  const defaults = useWorkspace((s) => s.settings?.defaults);
  const project = useWorkspace((s) => s.projects.find((p) => p.id === projectId));
  const models = useWorkspace((s) => s.models);
  const [options, setOptions] = useState(() => defaults && newThreadOptions(defaults, project, models));
  // In the store, not local state, so the text survives the panel unmounting when its tab is hidden.
  const attachKey = newThreadKey(projectId);
  const draft = useDrafts((s) => s.drafts[attachKey] ?? "");
  const setDraft = useDrafts((s) => s.setDraft);
  const externalAgents = useMentionableAgents(projectId);
  const skills = useOfferedSkills(projectId);
  const slashCommands = useSlashCommands(null);
  const [scheduling, setScheduling] = useState(false);
  // Null until picked: the engine then uses `runners.defaultTarget`, which the picker shows.
  const [target, setTarget] = useState<RunnerId | null>(null);
  const defaultTarget = useRunners((s) => defaultRunnerId(s.list));
  if (!options) return null;

  const start = async (prompt: string, _action: SendAction, attachments: AttachmentUpload[], shareWith: string[], focusFile: string | null) => {
    const threadId = await api.createThread(projectId, prompt, options, attachments, shareWith, focusFile, target);
    recordModelUse(options.model);
    onCreated(threadId);
    if (focusFile) showFileChanges(threadId, focusFile);
  };
  const hint = newProject
    ? "Gets its own folder and git repo."
    : project?.isGit
      ? `Runs on its own branch in ${project.name}.`
      : `Runs in ${project?.name ?? "this folder"}.`;
  const shared = { options, onOptionsChange: setOptions, draft, onDraftChange: (text: string) => setDraft(attachKey, text) };

  const view = (
    <main className="flex h-full min-h-0 flex-col justify-center">
      <div className="mx-auto flex w-full max-w-3xl items-end justify-between gap-4 px-6 pb-3">
        <div className="min-w-0">
          <h1 className="text-2xl font-semibold tracking-tight">{newProject ? "New project" : "New thread"}</h1>
          <p className="mt-1 truncate text-muted-foreground">{hint}</p>
        </div>
        <TargetToggle projectName={project?.name ?? "This project"} newProject={newProject} onChange={onNewProjectChange} />
      </div>
      {newProject ? (
        <NewProjectComposer {...shared} placeholder="Describe the project" onCreated={onProjectCreated} />
      ) : (
        <Composer
          {...shared}
          onSend={start}
          attachKey={attachKey}
          placeholder="Describe a task"
          mentions={newThreadMentions(externalAgents)}
          skills={skills}
          slashCommands={slashCommands}
          onSchedule={() => setScheduling(true)}
          runner={<RunnerPicker value={target ?? defaultTarget} onChange={setTarget} />}
          accessory={<ScheduleButton onClick={() => setScheduling(true)} />}
        />
      )}
      {scheduling && (
        <ScheduleDialog
          projectId={projectId}
          initial={emptyDraft(draft)}
          runner={{ value: target ?? defaultTarget, onChange: setTarget }}
          heading="Schedule a thread"
          submitLabel="Schedule"
          onSubmit={async (picked) => {
            const threadId = await scheduleThread(projectId, picked, options, target);
            setDraft(attachKey, "");
            onCreated(threadId);
          }}
          onClose={() => setScheduling(false)}
        />
      )}
    </main>
  );
  return (
    <FileDropZone attachKey={newProject ? NEW_PROJECT_ATTACH_KEY : attachKey} className="h-full">
      {view}
    </FileDropZone>
  );
}
