import { Check, X } from "lucide-react";
import { useMemo, useRef, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { Highlighted } from "@/components/search/Highlighted";
import { focusFirstRow, stepRowFocus } from "@/components/search/list-focus";
import { SearchField } from "@/components/search/SearchField";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { RunnerPicker } from "@/features/runners/RunnerPicker";
import type { AgentId, ProjectId, RunnerId, WaitFor } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useAgents } from "@/store/agents-store";
import { candidateThreads, draftProblem, filterByTitle, nextHour, toggleThread, type ScheduleDraft } from "./picker";
import { DEPENDENCY_LABEL, dependencyStatus } from "./schedule";

interface ScheduleDialogProps {
  projectId: ProjectId;
  /** The thread being edited, which can't wait for itself. */
  exclude?: AgentId | null;
  initial: ScheduleDraft;
  heading: string;
  submitLabel: string;
  /** Throws to keep the dialog open (with the error shown). */
  onSubmit: (draft: ScheduleDraft) => Promise<void>;
  onClose: () => void;
  /** Where a new thread runs, when it's being created; it can only wait for threads there. */
  runner?: { value: RunnerId; onChange: (id: RunnerId) => void };
}

const THREAD_ROW = "[data-thread-row]";

const WAIT_FOR: { value: WaitFor; label: string }[] = [
  { value: "allDone", label: "All of them" },
  { value: "anyDone", label: "Any of them" },
];

/** Picks what a scheduled thread waits for: threads to finish, a time, or both. */
export function ScheduleDialog({ projectId, exclude = null, initial, heading, submitLabel, onSubmit, onClose, runner }: ScheduleDialogProps) {
  const [draft, setDraft] = useState(initial);
  const [query, setQuery] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const agents = useAgents((s) => s.agents);
  const candidates = useAgents(useShallow((s) => candidateThreads(s, projectId, exclude, initial.threadIds, runner?.value ?? null)));
  const shown = useMemo(() => filterByTitle(candidates, query), [candidates, query]);
  const problem = draftProblem(draft);
  const searchRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLUListElement>(null);

  const submit = async () => {
    if (problem || saving) return;
    setSaving(true);
    setError(null);
    try {
      await onSubmit(draft);
      onClose();
    } catch (err) {
      setError(String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent
        className="flex max-h-[85vh] flex-col gap-4 sm:max-w-lg"
        // Escape in the search clears it first; the dialog closes on the next one.
        onEscapeKeyDown={(e) => {
          if (query && e.target === searchRef.current) e.preventDefault();
        }}
      >
        <DialogHeader>
          <DialogTitle>{heading}</DialogTitle>
        </DialogHeader>
        <Textarea
          value={draft.prompt}
          onChange={(e) => setDraft({ ...draft, prompt: e.target.value })}
          placeholder="What should it do?"
          rows={3}
          className="max-h-40 resize-none"
        />
        <section className="flex min-h-0 flex-col gap-2">
          <div className="flex items-center justify-between gap-2">
            <span className="text-sm text-muted-foreground">Start after</span>
            {draft.threadIds.length > 1 && (
              <div className="flex gap-1">
                {WAIT_FOR.map(({ value, label }) => (
                  <Button
                    key={value}
                    size="sm"
                    variant={draft.when === value ? "secondary" : "ghost"}
                    onClick={() => setDraft({ ...draft, when: value })}
                    className="h-7"
                  >
                    {label}
                  </Button>
                ))}
              </div>
            )}
          </div>
          <SearchField
            value={query}
            onChange={setQuery}
            label="Search threads"
            placeholder="Search threads"
            inputRef={searchRef}
            onArrowDown={() => focusFirstRow(listRef.current, THREAD_ROW)}
            count={query.trim() ? shown.length : null}
          />
          <ul
            ref={listRef}
            onKeyDown={(e) => stepRowFocus(e, THREAD_ROW, () => searchRef.current?.focus())}
            className="max-h-56 min-h-0 overflow-y-auto"
          >
            {candidates.length === 0 && <li className="px-2 py-1.5 text-sm text-muted-foreground">No threads.</li>}
            {shown.map((thread) => {
              const id = thread.info.id;
              const picked = draft.threadIds.includes(id);
              const status = dependencyStatus(agents, id);
              return (
                <li key={id}>
                  <button
                    type="button"
                    data-thread-row=""
                    aria-pressed={picked}
                    onClick={() => setDraft(toggleThread(draft, id))}
                    className="flex w-full min-w-0 items-center gap-2.5 rounded-md px-2 py-1.5 text-left hover:bg-accent"
                  >
                    <span className={cn("grid size-4 shrink-0 place-items-center rounded border", picked && "border-foreground bg-foreground text-background")}>
                      {picked && <Check className="size-3" strokeWidth={3} />}
                    </span>
                    <span className="min-w-0 flex-1 truncate">
                      <Highlighted text={thread.info.title} query={query} />
                    </span>
                    <span className={cn("shrink-0 text-xs", status === "failed" ? "text-status-failed" : "text-muted-foreground")}>
                      {DEPENDENCY_LABEL[status]}
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        </section>
        <section className="flex items-center gap-2">
          <span className="text-sm text-muted-foreground">At</span>
          {draft.time === "" ? (
            <Button size="sm" variant="ghost" onClick={() => setDraft({ ...draft, time: nextHour(Date.now()) })}>
              Add a time
            </Button>
          ) : (
            <>
              <Input
                type="datetime-local"
                value={draft.time}
                onChange={(e) => setDraft({ ...draft, time: e.target.value })}
                className="w-auto"
              />
              <Button size="icon" variant="ghost" aria-label="No time" onClick={() => setDraft({ ...draft, time: "" })} className="size-8">
                <X className="size-4" />
              </Button>
            </>
          )}
        </section>
        {runner && (
          // A container, so the picker shows the runner's name rather than only its icon.
          <section className="@container">
            <RunnerPicker
              label="Runs on"
              value={runner.value}
              onChange={(id) => {
                runner.onChange(id);
                // Threads picked on the other runner can't be waited for from this one.
                if (id !== runner.value) setDraft({ ...draft, threadIds: [] });
              }}
            />
          </section>
        )}
        <DialogFooter className="items-center">
          <span className={cn("mr-auto text-sm", error ? "text-status-failed" : "text-muted-foreground")}>{error ?? problem}</span>
          <Button variant="ghost" onClick={onClose} disabled={saving}>
            Cancel
          </Button>
          <Button onClick={() => void submit()} disabled={problem !== null || saving}>
            {submitLabel}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
