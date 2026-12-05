import { useEffect, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { Collapse } from "@/components/Collapse";
import { Button } from "@/components/ui/button";
import { usePreferences, useSetting } from "@/features/preferences/store";
import { useActiveProject } from "@/features/workspace/tabs-store";
import { useLoad } from "@/hooks/use-load";
import { useNow } from "@/hooks/use-now";
import { api } from "@/lib/api";
import type { AgentId } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { AUTO_ARCHIVE_KEY, AUTO_CLEANUP_HOURS, countThreads, isAutoCleanupOn, isSnoozed, selectCleanup } from "./cleanup";
import { moveFinished } from "./cleanup-actions";
import { useCleanup } from "./cleanup-store";

/** Offers to move finished threads to Done when many have piled up; Review lets you untick some first. */
export function CleanupBanner() {
  const projectId = useActiveProject();
  // Threads become finished as time passes, so the count is redone every minute too.
  const now = useNow(true, 60_000);
  const finished = useAgents(useShallow((s) => selectCleanup(s, projectId, now)));
  const snooze = useCleanup((s) => (projectId ? s.snoozed[projectId] : undefined));
  const snoozeProject = useCleanup((s) => s.snooze);
  const prefsLoaded = usePreferences((s) => s.prefs !== null);
  const loadPrefs = usePreferences((s) => s.load);
  const autoHours = useSetting<number>(AUTO_ARCHIVE_KEY, 0);
  const [reviewing, setReviewing] = useState(false);
  const [unchecked, setUnchecked] = useState<ReadonlySet<AgentId>>(new Set());
  // The last non-empty list stays on screen while the banner collapses.
  const [shown, setShown] = useState(finished);
  if (finished.length > 0 && finished !== shown) setShown(finished);

  useEffect(() => {
    void loadPrefs();
  }, [loadPrefs]);

  const open =
    projectId !== null &&
    prefsLoaded &&
    finished.length > 0 &&
    !isSnoozed(snooze, finished.length, now) &&
    !isAutoCleanupOn(autoHours);
  const checked = finished.filter((t) => !unchecked.has(t.info.id)).map((t) => t.info.id);

  const close = () => {
    setReviewing(false);
    setUnchecked(new Set());
  };
  const move = (always: boolean) => {
    if (!projectId) return;
    close();
    void moveFinished(projectId, reviewing ? checked : finished.map((t) => t.info.id), finished.length, always);
  };
  const notNow = () => {
    if (!projectId) return;
    close();
    snoozeProject(projectId, finished.length, Date.now());
  };
  const toggle = (id: AgentId) =>
    setUnchecked((prev) => {
      const next = new Set(prev);
      if (!next.delete(id)) next.add(id);
      return next;
    });

  return (
    <Collapse open={open}>
      <section className="mb-2 border-b pb-2">
        <p className="px-4 pt-1 text-sm text-muted-foreground">
          {countThreads(shown.length, "finished")}. Move them to Done?
        </p>
        <div className="flex flex-wrap items-center gap-1 px-3 pt-1.5">
          <Button size="xs" variant="outline" disabled={reviewing && checked.length === 0} onClick={() => move(false)}>
            Move
          </Button>
          <Button size="xs" variant="ghost" aria-expanded={reviewing} onClick={() => setReviewing(!reviewing)}>
            Review
          </Button>
          <Button size="xs" variant="ghost" onClick={notNow}>
            Not now
          </Button>
          <Button
            size="xs"
            variant="ghost"
            title={`Move them now, and finished threads after ${AUTO_CLEANUP_HOURS} hours from now on`}
            disabled={reviewing && checked.length === 0}
            onClick={() => move(true)}
          >
            Always
          </Button>
        </div>
        <Collapse open={reviewing}>
          <ul className="flex flex-col pt-1.5">
            {shown.map((thread) => (
              <ReviewRow
                key={thread.info.id}
                thread={thread}
                checked={!unchecked.has(thread.info.id)}
                onToggle={() => toggle(thread.info.id)}
              />
            ))}
          </ul>
        </Collapse>
      </section>
    </Collapse>
  );
}

/** One finished thread in the review list, with how many files it changed (fetched while listed). */
function ReviewRow({ thread, checked, onToggle }: { thread: AgentState; checked: boolean; onToggle: () => void }) {
  const id = thread.info.id;
  const changes = useLoad(id, () => api.listChanges(id));
  const changed = changes.status === "ready" ? changes.data.length : 0;

  return (
    <li>
      <label className="flex cursor-pointer items-center gap-2 rounded-md px-4 py-1 text-sm hover:bg-accent">
        <input type="checkbox" checked={checked} onChange={onToggle} className="size-3.5 shrink-0 accent-foreground" />
        <span className="min-w-0 flex-1 truncate">{thread.info.title}</span>
        {changed > 0 && (
          <span className="shrink-0 text-xs text-muted-foreground tabular-nums" title="Changed files in its worktree">
            {changed} {changed === 1 ? "file" : "files"}
          </span>
        )}
      </label>
    </li>
  );
}
