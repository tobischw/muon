import { useRef, useState } from "react";
import { Pencil, Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import type { MemoryScope, ProjectId } from "@/lib/protocol";
import { changeMemory } from "./actions";
import { commitDraft, type MemoryDraft, type MemoryOp } from "./memory";
import type { ProjectAccess } from "./project-access";
import { useProjectMemory } from "./use-project-memory";

const GROUPS: { scope: MemoryScope; title: string; hint: string }[] = [
  { scope: "shared", title: "Shared", hint: "MEMORY.md in the project, seen by the team" },
  { scope: "private", title: "Private", hint: "Only you, kept outside the repository" },
];

/**
 * What agents remember about the project, with inline edit, delete and Add where `access` allows.
 * A shared project has shared memory only.
 */
export function MemorySection({ projectId, access }: { projectId: ProjectId; access: ProjectAccess }) {
  const { load, refresh } = useProjectMemory(projectId);
  const [draft, setDraft] = useState<MemoryDraft | null>(null);
  if (load.status !== "ready") return null;
  const groups = GROUPS.filter((g) => g.scope === "shared" || access.privateMemory);

  const run = async (op: MemoryOp | null) => {
    if (op && (await changeMemory(projectId, op))) refresh();
  };
  const commit = async () => {
    if (!draft) return;
    setDraft(null);
    await run(commitDraft(draft));
  };

  return (
    <section aria-label="Memory" className="flex max-h-[35%] shrink-0 flex-col gap-3 overflow-y-auto border-b px-4 py-3">
      {groups.map(({ scope, title, hint }) => {
        const entries = load.data[scope];
        const editable = scope === "private" || access.editMemory;
        const adding = draft?.scope === scope && draft.original === null;
        return (
          <div key={scope}>
            <div className="flex h-6 items-center gap-2 pb-1">
              <h2 className="text-xs text-muted-foreground" title={hint}>
                {title} memory
              </h2>
              <span className="flex-1" />
              {editable && (
                <Button size="xs" variant="ghost" onClick={() => setDraft({ scope, original: null, text: "" })}>
                  <Plus />
                  Add
                </Button>
              )}
            </div>
            <ul className="flex flex-col gap-0.5">
              {entries.map((entry) =>
                draft?.scope === scope && draft.original === entry ? (
                  <DraftRow key={entry} draft={draft} onChange={setDraft} onCommit={commit} onCancel={() => setDraft(null)} />
                ) : (
                  <EntryRow
                    key={entry}
                    text={entry}
                    onEdit={editable ? () => setDraft({ scope, original: entry, text: entry }) : null}
                    onDelete={editable ? () => void run({ op: "remove", scope, text: entry }) : null}
                  />
                ),
              )}
              {adding && <DraftRow draft={draft} onChange={setDraft} onCommit={commit} onCancel={() => setDraft(null)} />}
              {entries.length === 0 && !adding && <li className="text-sm text-muted-foreground">Nothing yet.</li>}
            </ul>
          </div>
        );
      })}
    </section>
  );
}

interface EntryRowProps {
  text: string;
  /** Null where you may only read the entry. */
  onEdit: (() => void) | null;
  onDelete: (() => void) | null;
}

function EntryRow({ text, onEdit, onDelete }: EntryRowProps) {
  return (
    <li className="group flex min-h-7 items-center gap-1 text-sm">
      <span className="selectable min-w-0 flex-1">{text}</span>
      {onEdit && onDelete && (
        <span className="flex shrink-0 opacity-0 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100">
          <Button size="icon-xs" variant="ghost" aria-label="Edit" className="text-muted-foreground" onClick={onEdit}>
            <Pencil />
          </Button>
          <Button size="icon-xs" variant="ghost" aria-label="Delete" className="text-muted-foreground" onClick={onDelete}>
            <Trash2 />
          </Button>
        </span>
      )}
    </li>
  );
}

interface DraftRowProps {
  draft: MemoryDraft;
  onChange: (draft: MemoryDraft) => void;
  onCommit: () => void;
  onCancel: () => void;
}

/** Enter saves, Escape cancels; leaving the field saves too. Whichever comes first counts. */
function DraftRow({ draft, onChange, onCommit, onCancel }: DraftRowProps) {
  const settled = useRef(false);
  const once = (action: () => void) => () => {
    if (settled.current) return;
    settled.current = true;
    action();
  };
  const commit = once(onCommit);
  const cancel = once(onCancel);
  return (
    <li>
      <Input
        autoFocus
        value={draft.text}
        placeholder="One short fact or preference"
        aria-label={draft.original === null ? "New memory entry" : "Memory entry"}
        className="h-7 text-sm"
        onChange={(e) => onChange({ ...draft, text: e.target.value })}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") commit();
          if (e.key === "Escape") cancel();
        }}
      />
    </li>
  );
}
