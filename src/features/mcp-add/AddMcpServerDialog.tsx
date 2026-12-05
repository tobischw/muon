import { useMemo, useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Textarea } from "@/components/ui/textarea";
import type { McpServerAdd, ProjectId } from "@/lib/protocol";
import { addServer, addServers } from "./actions";
import { CandidateList } from "./CandidateList";
import { addFromForm, emptyForm, entryOfForm, formProblem, SCOPE_OPTIONS, type McpServerForm } from "./form";
import { Choice, McpServerFields } from "./McpServerFields";
import { ServerSummary } from "./ServerSummary";
import { applySnippet, toCandidate, togglePicked } from "./snippet";
import type { McpEntry } from "./server";

interface AddMcpServerDialogProps {
  projectId: ProjectId;
  initial?: McpServerForm;
  heading?: string;
  submitLabel?: string;
  /** Instead of adding it: e.g. answering an agent's proposal. Throws to keep the dialog open. */
  onSubmit?: (add: McpServerAdd) => Promise<void>;
  onClose: () => void;
}

/** Adds an MCP server from a pasted Claude Code snippet or the form; several from a snippet are picked from a list. */
export function AddMcpServerDialog({ projectId, initial, heading = "Add MCP server", submitLabel = "Add", onSubmit, onClose }: AddMcpServerDialogProps) {
  const [form, setForm] = useState(() => initial ?? emptyForm());
  const [snippet, setSnippet] = useState("");
  const [snippetError, setSnippetError] = useState<string | null>(null);
  const [entries, setEntries] = useState<{ name: string; entry: McpEntry }[] | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [saving, setSaving] = useState(false);

  const candidates = useMemo(() => (entries ?? []).map((e) => toCandidate(e.name, e.entry, form.scope)), [entries, form.scope]);
  const entry = entryOfForm(form);
  const problem = entries ? (picked.size === 0 ? "Pick a server" : null) : formProblem(form);

  const paste = (text: string) => {
    setSnippet(text);
    const result = applySnippet(form, text);
    setSnippetError(result && "error" in result ? result.error : null);
    if (!result || "error" in result) {
      setEntries(null);
    } else if ("form" in result) {
      setEntries(null);
      setForm(result.form);
    } else {
      setEntries(result.entries);
      const ready = result.entries.map((e) => toCandidate(e.name, e.entry, form.scope)).filter((c) => c.add);
      setPicked(new Set(ready.map((c) => c.name)));
    }
  };

  const save = async () => {
    if (problem || saving) return;
    setSaving(true);
    try {
      if (entries) {
        const adds = candidates.flatMap((c) => (c.add && picked.has(c.name) ? [c.add] : []));
        const failed = await addServers(projectId, adds);
        if (failed.length > 0) return setPicked(new Set(failed));
      } else {
        const result = addFromForm(form);
        if ("error" in result) return;
        await (onSubmit ?? ((add) => addServer(projectId, add)))(result.add);
      }
      onClose();
    } catch {
      // The toast says why; the dialog stays open to fix it.
    } finally {
      setSaving(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="flex max-h-[85vh] flex-col gap-4 overflow-y-auto sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{heading}</DialogTitle>
        </DialogHeader>
        {!onSubmit && (
          <div className="flex flex-col gap-1">
            <Textarea
              value={snippet}
              onChange={(e) => paste(e.target.value)}
              placeholder="Paste a Claude Code snippet"
              rows={2}
              className="max-h-32 resize-none font-mono text-xs"
            />
            {snippetError && <p className="text-sm text-status-failed">{snippetError}</p>}
          </div>
        )}
        {entries ? (
          <>
            <CandidateList
              candidates={candidates}
              picked={picked}
              onToggle={(name) => setPicked((p) => togglePicked(p, name))}
            />
            <Choice options={SCOPE_OPTIONS} value={form.scope} onChange={(scope) => setForm({ ...form, scope })} />
          </>
        ) : (
          <>
            <McpServerFields form={form} onChange={setForm} />
            {entry && <ServerSummary entry={entry} />}
          </>
        )}
        <DialogFooter className="items-center">
          <span className="mr-auto text-sm text-muted-foreground">{problem}</span>
          <Button variant="ghost" onClick={onClose} disabled={saving}>
            Cancel
          </Button>
          <Button onClick={() => void save()} disabled={problem !== null || saving}>
            {submitLabel}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
