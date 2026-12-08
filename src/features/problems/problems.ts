// Problems agents reported with their task or environment (`report_problem`), as the sidebar,
// the schedule rows and the notifications count and word them. Pure.
import type { AgentId, ProblemKind, ProblemReport } from "@/lib/protocol";
import type { AgentState } from "@/store/agents";
import { runsOf } from "@/features/schedule/recurring";

/** Problems reported in a thread: by its own agent and every agent under it. */
export function problemsIn(agents: Record<AgentId, AgentState>, threadId: AgentId): number {
  let count = 0;
  for (const agent of Object.values(agents)) {
    if (agent.problems.length > 0 && agent.info.rootId === threadId) count += agent.problems.length;
  }
  return count;
}

/** Problems reported in a recurring schedule's latest run. */
export function problemsInLatestRun(agents: Record<AgentId, AgentState>, scheduleId: string): number {
  const latest = runsOf(agents, scheduleId)[0];
  return latest ? problemsIn(agents, latest.info.id) : 0;
}

/** "1 problem reported", "3 problems reported". */
export function problemsLine(count: number): string {
  return count === 1 ? "1 problem reported" : `${count} problems reported`;
}

const KIND_LABEL: Record<ProblemKind, string> = {
  task: "Task problem",
  environment: "Environment problem",
  tool: "Tool problem",
};

/** How a report reads in the transcript: "Environment problem: The staging key is rejected". */
export function problemLine(report: ProblemReport): string {
  return `${report.kind ? KIND_LABEL[report.kind] : "Problem"}: ${report.summary}`;
}

/**
 * Whether a report comes from a run nobody watches as it works, so it's worth a notification: a
 * scheduled or recurring thread, or a subagent of one. `thread` is the reporting agent's thread.
 */
export function isUnattended(thread: AgentState): boolean {
  return Boolean(thread.schedule);
}
