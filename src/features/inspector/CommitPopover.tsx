import { GitCommitHorizontal } from "lucide-react";
import { useState, type FormEvent } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { api } from "@/lib/api";
import type { AgentId } from "@/lib/protocol";

/** Commit the thread's worktree with a message that defaults to the thread title. */
export function CommitPopover({ agentId, defaultMessage }: { agentId: AgentId; defaultMessage: string }) {
  const [open, setOpen] = useState(false);
  const [message, setMessage] = useState(defaultMessage);
  const [busy, setBusy] = useState(false);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!message.trim()) return;
    setBusy(true);
    try {
      const sha = await api.commitThread(agentId, message.trim());
      toast.success("Committed", { description: sha });
      setOpen(false);
    } catch (err) {
      toast.error("Couldn't commit", { description: String(err) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Popover
      open={open}
      onOpenChange={(next) => {
        if (next) setMessage(defaultMessage);
        setOpen(next);
      }}
    >
      <PopoverTrigger asChild>
        <Button size="sm" variant="outline">
          <GitCommitHorizontal className="size-3.5" />
          Commit
        </Button>
      </PopoverTrigger>
      <PopoverContent align="end" className="w-80">
        <form onSubmit={submit} className="flex flex-col gap-2">
          <label htmlFor="commit-message" className="text-sm font-medium">
            Commit message
          </label>
          <Input id="commit-message" autoFocus value={message} onChange={(e) => setMessage(e.target.value)} />
          <Button type="submit" size="sm" disabled={!message.trim() || busy} className="self-end">
            Commit
          </Button>
        </form>
      </PopoverContent>
    </Popover>
  );
}
