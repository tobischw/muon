import { useAgents } from "@/store/agents-store";
import type { Schedule } from "@/lib/protocol";
import { scheduleLine } from "./schedule";

/** "Waiting for 2 threads", "At 18:00", or (amber) why it's blocked; follows its dependencies live. */
export function ScheduleLine({ schedule }: { schedule: Schedule }) {
  const agents = useAgents((s) => s.agents);
  const line = scheduleLine(schedule, agents, Date.now());
  if (schedule.state !== "blocked") return <>{line}</>;
  return (
    <>
      <span className="text-status-waiting">Needs you</span> · {line}
    </>
  );
}
