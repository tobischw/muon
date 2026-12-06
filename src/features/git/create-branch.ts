// What the Create branch dialog says about the engine's answers. Pure.
import type { CreateBranchOutcome } from "@/lib/protocol";

type Exists = Extract<CreateBranchOutcome, { kind: "exists" }>;
type Created = Extract<CreateBranchOutcome, { kind: "created" }>;

/** A branch of the name is there already: whether it can be moved, in a sentence. */
export function existsMessage(name: string, { local, remote, movable }: Exists): string {
  const where = local && remote ? "on origin and on this Mac" : remote ? "on origin" : "on this Mac";
  return movable
    ? `${name} already exists ${where}, made from this thread. Move it to the thread's latest commit?`
    : `${name} already exists ${where}. Pick another name.`;
}

/** The toast once it's made. */
export function createdMessage({ name, pushedTo, local }: Created): string {
  if (pushedTo && local) return `Pushed ${name} to ${pushedTo} and made it on this Mac`;
  if (pushedTo) return `Pushed ${name} to ${pushedTo}`;
  return `Made ${name} on this Mac`;
}
