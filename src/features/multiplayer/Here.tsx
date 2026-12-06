import { Users } from "lucide-react";
import { useRunners } from "@/features/runners/store";
import { openPanel } from "@/features/workspace/open";
import { useActiveProject } from "@/features/workspace/tabs-store";
import { LOCAL_RUNNER, type ProjectId, type SharedProjectRef } from "@/lib/protocol";
import { connectedTo, hereCount, hereLabel } from "./presence";
import { usePeopleHere } from "./use-presence";
import { useMultiplayerEnabled } from "./use-people";

/** "2 here" on a project's tab while others are in it (ux §6). */
export function ProjectHere({ projectId }: { projectId: ProjectId }) {
  const enabled = useMultiplayerEnabled();
  const { people, now } = usePeopleHere();
  const label = enabled ? hereLabel(hereCount(people, now, projectId)) : null;
  if (!label) return null;
  return <span className="shrink-0 text-xs text-muted-foreground tabular-nums">{label}</span>;
}

const NONE: SharedProjectRef[] = [];

/**
 * While this Mac shares a project and anyone else is connected, a quiet "2 here" in the title
 * bar: other people can see it and ask its agents to run things here (ux §2). Opens People.
 */
export function SharingHere() {
  const enabled = useMultiplayerEnabled();
  const { people } = usePeopleHere();
  const shared = useRunners((s) => s.list.find((r) => r.local)?.projects ?? NONE);
  const active = useActiveProject();
  const label = enabled && shared.length > 0 ? hereLabel(connectedTo(people, LOCAL_RUNNER)) : null;
  if (!label) return null;
  const projectId = shared.find((p) => p.id === active)?.id ?? shared[0].id;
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
