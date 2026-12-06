// What you can do with a project's context document and memory where it runs (docs/multiplayer/
// protocol.md §4.2). On your own Mac, everything. In a project someone shares with you, everyone
// reads both and admins change them by hand; a build runs on the host's keys, so only its owner
// starts one. Pure.
import type { Role } from "@/lib/protocol";
import { atLeast, type Computer } from "@/features/multiplayer/people";

export interface ProjectAccess {
  /** Write the context document by hand. */
  editContext: boolean;
  /** Build it, update it, or retry a failed build. */
  buildContext: boolean;
  /** Stop a running build, as any agent can be stopped. */
  stopBuild: boolean;
  /** Add, change and remove shared memory (MEMORY.md) entries. */
  editMemory: boolean;
  /** Private memory is shown only for a project nobody shares: a shared project's agents work for several people and use none. */
  privateMemory: boolean;
}

/** `computer` is where the project runs (null when nobody shares it); `role` is yours there. */
export function projectAccess(computer: Computer | null, role: Role | null): ProjectAccess {
  if (computer === null || computer.mine) {
    return { editContext: true, buildContext: true, stopBuild: true, editMemory: true, privateMemory: computer === null };
  }
  const admin = atLeast(role, "admin");
  return { editContext: admin, buildContext: false, stopBuild: atLeast(role, "collaborator"), editMemory: admin, privateMemory: false };
}
