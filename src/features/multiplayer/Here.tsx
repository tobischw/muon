import { Users } from "lucide-react";
import { useRunners } from "@/features/runners/store";
import { openPanel } from "@/features/workspace/open";
import { LOCAL_RUNNER, type ProjectId, type SharedProjectRef } from "@/lib/protocol";
import { connectedTo, hereCount, hereLabel } from "./presence";
import { sharedTabLabel } from "./presence-stack";
import { usePeopleHere } from "./use-presence";
import { useComputer, useMultiplayerEnabled } from "./use-people";

/** A shared project's tab: a small shared mark, with how many others are in it now (ux §6). */
export function SharedMark({ projectId }: { projectId: ProjectId }) {
  const enabled = useMultiplayerEnabled();
  const computer = useComputer(projectId);
  const { people, now } = usePeopleHere();
  if (!enabled || !computer) return null;
  const others = hereCount(people, now, projectId);
  const label = sharedTabLabel(others);
  return (
    <span role="img" aria-label={label} title={label} className="flex shrink-0 items-center gap-0.5 text-xs text-muted-foreground tabular-nums">
      <Users aria-hidden className="size-3" />
      {others > 0 && others}
    </span>
  );
}

const NONE: SharedProjectRef[] = [];

/**
 * While this Mac shares a project and anyone else is connected, a quiet "2 here" in the title
 * bar: other people can see it and ask its agents to run things here (ux §2). Shown while
 * another project is open; a shared one shows its people instead. Opens Multiplayer.
 */
export function SharingHere() {
  const enabled = useMultiplayerEnabled();
  const { people } = usePeopleHere();
  const shared = useRunners((s) => s.list.find((r) => r.local)?.projects ?? NONE);
  const label = enabled && shared.length > 0 ? hereLabel(connectedTo(people, LOCAL_RUNNER)) : null;
  if (!label) return null;
  const projectId = shared[0].id;
  return (
    <button
      type="button"
      title="Others are in projects you share from this Mac"
      onClick={() => openPanel({ kind: "people", projectId })}
      className="flex h-7 shrink-0 items-center gap-1.5 rounded-md px-2 text-xs text-muted-foreground tabular-nums hover:bg-accent hover:text-foreground"
    >
      <Users className="size-3.5" />
      {label}
    </button>
  );
}
