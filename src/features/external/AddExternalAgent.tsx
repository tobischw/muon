import { useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { api } from "@/lib/api";
import type { DiscoveredAgent } from "@/lib/protocol";
import { CardBody } from "./AgentCardDetails";
import { cardSummary, signatureLabel } from "./card";
import { ParticipantAvatar } from "./ParticipantAvatar";
import { reloadExternalAgents } from "./store";

/**
 * "Add agent": paste a URL, Muon reads and checks its Agent Card, shows what it found (skills, the
 * credential it needs, the endpoint it will use), and saves it to `~/.muon/agents/<id>.json`.
 */
export function AddExternalAgent() {
  const [open, setOpen] = useState(false);
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [found, setFound] = useState<DiscoveredAgent | null>(null);
  const [name, setName] = useState("");
  const reset = () => {
    setOpen(false);
    setUrl("");
    setError(null);
    setFound(null);
  };
  const discover = async () => {
    if (!url.trim()) return;
    setBusy(true);
    setError(null);
    setFound(null);
    try {
      const agent = await api.discoverExternalAgent(url.trim());
      setFound(agent);
      setName(agent.card.name);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };
  const add = async () => {
    if (!found) return;
    setBusy(true);
    try {
      await api.addExternalAgent(found.card.cardUrl, found.suggestedId, name.trim() || found.card.name);
      toast.success(`Added ${name.trim() || found.card.name}`);
      reloadExternalAgents();
      reset();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };
  if (!open) {
    return (
      <button
        type="button"
        onClick={() => setOpen(true)}
        className="self-start py-2 text-sm text-muted-foreground underline-offset-2 hover:text-foreground hover:underline"
      >
        Add agent…
      </button>
    );
  }
  const card = found?.card;
  const usable = card?.endpoint != null && !found?.existing;
  return (
    <div className="flex flex-col gap-2 rounded-md border p-3">
      <form
        className="flex items-center gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          void discover();
        }}
      >
        <Input
          autoFocus
          spellCheck={false}
          aria-label="Agent URL"
          placeholder="https://river.example.com"
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          onKeyDown={(e) => e.key === "Escape" && reset()}
          data-consumes-escape=""
          className="h-8 font-mono"
        />
        <Button type="submit" size="sm" variant="outline" disabled={busy || !url.trim()}>
          {busy && !found ? "Reading…" : "Find"}
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={reset}>
          Cancel
        </Button>
      </form>
      {error && <p className="text-sm text-foreground">{error}</p>}
      {card && found && (
        <div className="flex items-start gap-3">
          <ParticipantAvatar name={card.name || "?"} icon={null} className="mt-0.5 size-7" />
          <div className="flex min-w-0 flex-1 flex-col gap-1">
            <p className="text-sm">
              <span className="font-medium">{card.name || "Unnamed agent"}</span>
              <span className="text-xs text-muted-foreground"> {cardSummary(card)}</span>
            </p>
            {card.description && <p className="text-sm text-muted-foreground">{card.description}</p>}
            <p className="text-xs text-muted-foreground">{signatureLabel(card.signature)}</p>
            {card.notes.map((note) => (
              <p key={note} className="text-xs">
                {note}
              </p>
            ))}
            <CardBody card={card} />
            {found.existing ? (
              <p className="text-sm text-muted-foreground">Already added as {found.existing}.</p>
            ) : (
              <div className="flex items-center gap-2">
                <Input
                  aria-label="Name to mention it by"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  className="h-8 max-w-48"
                />
                <Button size="sm" onClick={() => void add()} disabled={busy || !usable}>
                  Add {name.trim() ? `@${name.trim()}` : ""}
                </Button>
                <span className="truncate text-xs text-muted-foreground">~/.muon/agents/{found.suggestedId}.json</span>
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
