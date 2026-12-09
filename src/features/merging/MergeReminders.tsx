import { useEffect } from "react";
import { toast } from "sonner";
import { isMainWindow } from "@/features/popout/window-mode";
import { settingValue } from "@/features/preferences/store";
import { openAgent, openPanel } from "@/features/workspace/open";
import { useAgents } from "@/store/agents-store";
import { mergeThread } from "./actions";
import { REMINDER_HOURS_KEY } from "./merge-state";
import { remember, useMergeStore } from "./merge-store";
import { dueReminders, reminderText } from "./reminders";
import { canMergeIn, whenFinishedNow } from "./use-merge";

/** How often finished threads are looked at for a reminder. */
const CHECK_MS = 60_000;
/** Long enough to read it and reach Merge. */
const REMINDER_TOAST_MS = 20_000;

/**
 * Renders nothing: now and then, one gentle toast about finished threads that sat unmerged for
 * longer than the setting allows. Each thread is reminded once per commit of its branch, by the
 * main window only, as with other once-per-app news.
 */
export function MergeReminders() {
  useEffect(() => {
    if (!isMainWindow()) return;
    const check = () => {
      const due = dueReminders({
        threads: Object.values(useAgents.getState().agents),
        reminded: useMergeStore.getState().reminded,
        now: Date.now(),
        hours: settingValue<number>(REMINDER_HOURS_KEY, 2),
        whenFinished: whenFinishedNow(),
        canMergeIn,
      });
      if (due.length === 0) return;
      for (const thread of due) remember("reminded", thread.info.id, thread.merge!.head);
      const { title, description } = reminderText(due);
      if (due.length === 1) {
        const id = due[0].info.id;
        toast(title, {
          description,
          duration: REMINDER_TOAST_MS,
          action: { label: "Merge", onClick: () => void mergeThread(id) },
          cancel: { label: "Show", onClick: () => openAgent(id, { keep: true }) },
        });
      } else {
        const projectId = due[0].info.projectId;
        toast(title, {
          description,
          duration: REMINDER_TOAST_MS,
          action: { label: "Show", onClick: () => openPanel({ kind: "sourceControl", projectId }) },
        });
      }
    };
    const timer = setInterval(check, CHECK_MS);
    return () => clearInterval(timer);
  }, []);
  return null;
}
