// Hooks over presence: who's looking at a project or thread now, with their member info, and
// whether this window has focus.
import { useMemo, useSyncExternalStore } from "react";
import type { AgentId, MemberInfo, ProjectId } from "@/lib/protocol";
import { useNow } from "@/hooks/use-now";
import { usePresence } from "./presence-store";
import { lookingAt, peopleHere, type PersonHere } from "./presence";
import { useMultiplayerEnabled, useSharedProject } from "./use-people";

/** How often faded presence is looked for. */
const FADE_TICK_MS = 5_000;

export interface PersonShown {
  person: PersonHere;
  member: MemberInfo;
}

/** Everyone the hosts say is here, and the time to judge fading by. */
export function usePeopleHere(): { people: PersonHere[]; now: number } {
  const byRunner = usePresence();
  const people = useMemo(() => peopleHere(byRunner), [byRunner]);
  const now = useNow(people.length > 0, FADE_TICK_MS);
  return { people, now };
}

/** The people looking at a project, or one of its threads, now; nothing while shared projects are off. */
export function useLookingAt(projectId: ProjectId, threadId?: AgentId): PersonShown[] {
  const enabled = useMultiplayerEnabled();
  const project = useSharedProject(projectId);
  const { people, now } = usePeopleHere();
  return useMemo(() => {
    if (!enabled || !project) return [];
    return lookingAt(people, now, { project: projectId, thread: threadId }).flatMap((person) => {
      const member = project.members[person.member];
      return member ? [{ person, member }] : [];
    });
  }, [enabled, project, people, now, projectId, threadId]);
}

function subscribeFocus(onChange: () => void): () => void {
  window.addEventListener("focus", onChange);
  window.addEventListener("blur", onChange);
  return () => {
    window.removeEventListener("focus", onChange);
    window.removeEventListener("blur", onChange);
  };
}

/** Whether this window has focus: away from it, this person shows as idle. */
export function useWindowFocused(): boolean {
  return useSyncExternalStore(subscribeFocus, () => document.hasFocus());
}
