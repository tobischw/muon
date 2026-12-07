// Tells the Dock which waiting threads wait on you (multiplayer/for-you.ts), so its badge and its
// "Waiting on you" leave out what's someone else's to answer.
import { api } from "@/lib/api";
import { viewerIn } from "@/features/multiplayer/for-you";
import { useRunners } from "@/features/runners/store";
import { useAgents } from "@/store/agents-store";
import { threadIdsWaitingOnYou } from "./needs-you";

/** Keeps the Dock told from now on; returns how to stop. */
export function followWaitingOnYou(): () => void {
  let seen: unknown[] = [];
  let told: string | null = null;
  const tell = () => {
    const { agents, shared } = useAgents.getState();
    const runners = useRunners.getState().list;
    // Most updates are streamed output: nothing that decides this changed.
    const now = [agents, shared, runners];
    if (now.every((part, i) => part === seen[i])) return;
    seen = now;
    const ids = threadIdsWaitingOnYou(useAgents.getState(), (projectId) => viewerIn(projectId, runners, shared));
    const key = ids.join(" ");
    if (key === told) return;
    told = key;
    // Best-effort, like the badge itself.
    api.setWaitingOnYou(ids).catch(() => {});
  };
  tell();
  const stops = [useAgents.subscribe(tell), useRunners.subscribe(tell)];
  return () => stops.forEach((stop) => stop());
}
