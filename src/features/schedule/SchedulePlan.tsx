import { Clock } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import type { AgentState } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { NoticeRow } from "@/features/chat/items/NoticeRow";
import { cancelSchedule, runNow, updateSchedule } from "./actions";
import { DependencyList } from "./DependencyList";
import { draftFrom } from "./picker";
import { baseLine, dependencies, formatAt, triggerTime } from "./schedule";
import { ScheduleDialog } from "./ScheduleDialog";

/** A scheduled thread before it starts: its prompt, what it waits for (live), and what to do now. */
export function SchedulePlan({ agent }: { agent: AgentState }) {
  const agents = useAgents((s) => s.agents);
  const [editing, setEditing] = useState(false);
  const schedule = agent.schedule;
  if (!schedule) return null;

  const id = agent.info.id;
  const blocked = schedule.state === "blocked";
  const deps = dependencies(agents, schedule.trigger);
  const anyDone = schedule.trigger.some((c) => c.type === "afterThreads" && c.when === "anyDone");
  const time = triggerTime(schedule.trigger);
  const base = baseLine(schedule.base, agents);
  const notices = agent.transcript.flatMap((item) => (item.kind === "notice" ? [item] : []));

  return (
    <main className="h-full min-h-0 overflow-y-auto">
      <div className="mx-auto flex max-w-3xl flex-col gap-6 px-6 py-7">
        <header className="flex flex-col gap-1">
          <span className="flex items-center gap-1.5 text-sm text-muted-foreground">
            <Clock className="size-3.5" />
            Scheduled
          </span>
          <h1 className="text-2xl font-semibold tracking-tight">{agent.info.title}</h1>
        </header>
        {blocked && (
          <p className="flex flex-col gap-0.5">
            <span className="font-medium text-status-waiting">Needs you</span>
            <span className="text-muted-foreground">{schedule.blockedReason ?? "It can’t start on its own."}</span>
          </p>
        )}
        <p className="selectable whitespace-pre-wrap">{schedule.prompt}</p>
        {deps.length > 0 && (
          <section className="flex flex-col gap-1">
            <h2 className="text-sm text-muted-foreground">{anyDone && deps.length > 1 ? "Starts after any of" : "Starts after"}</h2>
            <DependencyList deps={deps} className="-mx-1.5" />
          </section>
        )}
        {(time !== null || base) && (
          <section className="flex flex-col gap-0.5 text-sm text-muted-foreground">
            {time !== null && <span>{deps.length > 0 ? "Then at" : "At"} {formatAt(time, Date.now())}</span>}
            {base && <span>{base}</span>}
          </section>
        )}
        <div className="flex flex-wrap gap-2">
          <Button size="sm" onClick={() => void runNow(id)}>
            {blocked ? "Run anyway" : "Run now"}
          </Button>
          <Button size="sm" variant="outline" onClick={() => setEditing(true)}>
            Edit
          </Button>
          <Button size="sm" variant="ghost" onClick={() => void cancelSchedule(id)}>
            Cancel
          </Button>
        </div>
        {notices.map((notice) => (
          <NoticeRow key={notice.key} message={notice.message} />
        ))}
      </div>
      {editing && (
        <ScheduleDialog
          projectId={agent.info.projectId}
          exclude={id}
          initial={draftFrom(schedule.prompt, schedule.trigger)}
          heading="Edit schedule"
          submitLabel="Save"
          onSubmit={(draft) => updateSchedule(id, draft)}
          onClose={() => setEditing(false)}
        />
      )}
    </main>
  );
}
