import { Switch } from "radix-ui";
import { useState } from "react";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Composer } from "@/features/chat/Composer";
import { useProjectFolders } from "@/features/agents/folders-store";
import { folderPaths } from "@/features/agents/folders";
import { useSlashCommands } from "@/features/extensions/contributions/use-slash-commands";
import { newThreadOptions } from "@/features/project/default-model";
import { useOfferedSkills } from "@/features/skills/use-slash-menu";
import type { AgentOptions, ProjectId, RecurringSchedule } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import { draftFromSchedule, emptyRecurringDraft, localTimeZone, recurringProblem, requestOf, type RecurringDraft } from "./recurring";
import { saveRecurring } from "./recurring-store";
import { RepeatPicker } from "./RepeatPicker";

const FALLBACK_OPTIONS: AgentOptions = { model: "", effort: "medium", mode: "autoEdit" };

interface RecurringDialogProps {
  projectId: ProjectId;
  /** The schedule being edited; a new one without. */
  schedule?: RecurringSchedule;
  onClose: () => void;
}

/**
 * Makes or edits a recurring schedule: its name, how it repeats, what each run starts from, its
 * folder, and the prompt in the thread composer (with `/` skills, model and effort), whose button saves.
 */
export function RecurringDialog({ projectId, schedule, onClose }: RecurringDialogProps) {
  const [now] = useState(() => Date.now());
  const [draft, setDraft] = useState<RecurringDraft>(() => (schedule ? draftFromSchedule(schedule, now) : emptyRecurringDraft(now)));
  const [prompt, setPrompt] = useState(schedule?.prompt ?? "");
  const defaults = useWorkspace((s) => s.settings?.defaults);
  const project = useWorkspace((s) => s.projects.find((p) => p.id === projectId));
  const models = useWorkspace((s) => s.models);
  const [options, setOptions] = useState<AgentOptions>(
    () => schedule?.options ?? (defaults ? newThreadOptions(defaults, project, models) : FALLBACK_OPTIONS),
  );
  const skills = useOfferedSkills(projectId);
  const slashCommands = useSlashCommands(null);
  const folders = folderPaths(useProjectFolders(projectId));
  const timeZone = schedule?.timeZone ?? localTimeZone();
  const problem = recurringProblem(draft, prompt);
  const set = (change: Partial<RecurringDraft>) => setDraft({ ...draft, ...change });

  const save = async (text: string) => {
    const why = recurringProblem(draft, text);
    if (why) throw new Error(why);
    await saveRecurring(projectId, schedule?.id ?? null, requestOf(draft, text, options, Date.now(), timeZone));
    onClose();
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="flex max-h-[90vh] flex-col gap-4 overflow-y-auto sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>{schedule ? "Edit recurring schedule" : "New recurring schedule"}</DialogTitle>
        </DialogHeader>
        <Input value={draft.title} onChange={(e) => set({ title: e.target.value })} placeholder="Name, like Weekly dependency check" aria-label="Name" autoFocus />
        <RepeatPicker value={draft.repeat} onChange={(repeat) => set({ repeat })} timeZone={timeZone} />
        <section className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
          <label className="flex items-center gap-2">
            <span className="text-muted-foreground">Starts from</span>
            <Input
              value={draft.base}
              onChange={(e) => set({ base: e.target.value })}
              placeholder={draft.fetchFirst ? "origin/main" : "main branch"}
              className="w-40"
              spellCheck={false}
            />
          </label>
          <label className="flex items-center gap-2" title="Runs git fetch before each run. Only remote branches change; your checkout stays as it is.">
            <Switch.Root
              checked={draft.fetchFirst}
              onCheckedChange={(fetchFirst) => set({ fetchFirst })}
              className="inline-flex h-5 w-9 shrink-0 items-center rounded-full bg-input transition-colors outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 data-[state=checked]:bg-primary"
            >
              <Switch.Thumb className="pointer-events-none block size-4 rounded-full bg-background shadow-sm transition-transform data-[state=checked]:translate-x-[18px] data-[state=unchecked]:translate-x-0.5" />
            </Switch.Root>
            Fetch first
          </label>
          {folders.length > 0 && (
            <label className="flex items-center gap-2">
              <span className="text-muted-foreground">Folder</span>
              <select
                value={draft.folderId ?? ""}
                onChange={(e) => set({ folderId: e.target.value || null })}
                className="h-8 rounded-md border bg-transparent px-2 text-sm text-foreground"
              >
                <option value="">None</option>
                {folders.map(({ folder, path }) => (
                  <option key={folder.id} value={folder.id}>
                    {path}
                  </option>
                ))}
              </select>
            </label>
          )}
        </section>
        <Composer
          options={options}
          onOptionsChange={setOptions}
          draft={prompt}
          onDraftChange={setPrompt}
          onSend={(text) => save(text)}
          placeholder="What should each run do?"
          submitLabel={schedule ? "Save" : "Create"}
          errorTitle="Couldn't save the schedule"
          skills={skills}
          slashCommands={slashCommands}
        />
        <span className="-mt-2 min-h-5 text-sm text-muted-foreground">{problem}</span>
      </DialogContent>
    </Dialog>
  );
}
