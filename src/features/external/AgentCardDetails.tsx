import { useState } from "react";
import { toast } from "sonner";
import { api } from "@/lib/api";
import type { AgentCardInfo, ExternalAgentSummary } from "@/lib/protocol";
import { authLine, cardSummary, freshness, problemLine, signatureLabel } from "./card";
import { reloadExternalAgents } from "./store";

const LINK = "shrink-0 underline-offset-2 hover:text-foreground hover:underline";

/**
 * An agent's Agent Card in Settings: one summary line and what needs attention (with "Use new
 * address" when its card moved the endpoint), the skills, endpoint and spec problems behind
 * "Details", and "Refresh card".
 */
export function AgentCardDetails({ agent }: { agent: ExternalAgentSummary }) {
  const [open, setOpen] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const card = agent.card;
  const refresh = async () => {
    setRefreshing(true);
    try {
      await api.refreshExternalAgentCard(agent.id);
      toast.success(`${agent.name}'s card is up to date`);
    } catch (err) {
      toast.error("Couldn't refresh the card", { description: String(err) });
    } finally {
      setRefreshing(false);
      reloadExternalAgents();
    }
  };
  const acceptMove = async () => {
    try {
      await api.acceptExternalAgentEndpoint(agent.id);
    } catch (err) {
      toast.error("Couldn't switch to the new address", { description: String(err) });
    } finally {
      reloadExternalAgents();
    }
  };
  const refreshButton = (
    <button type="button" onClick={() => void refresh()} disabled={refreshing} className={LINK}>
      {refreshing ? "Refreshing…" : "Refresh card"}
    </button>
  );
  if (!card) {
    return (
      <p className="flex items-baseline gap-2 text-xs text-muted-foreground">
        <span>Card not read yet</span>
        {refreshButton}
      </p>
    );
  }
  return (
    <div className="flex flex-col gap-1 text-xs text-muted-foreground">
      <p className="flex min-w-0 items-baseline gap-2">
        <span className="min-w-0 truncate">{[cardSummary(card), signatureLabel(card.signature)].filter(Boolean).join(" · ")}</span>
        <button type="button" onClick={() => setOpen(!open)} aria-expanded={open} className={LINK}>
          {open ? "Hide details" : "Details"}
        </button>
        {refreshButton}
      </p>
      {card.notes.map((note) => (
        <p key={note} className="text-foreground">
          {note}
        </p>
      ))}
      {card.movedEndpoint && (
        <p className="flex min-w-0 items-baseline gap-2">
          <span className="selectable min-w-0 truncate font-mono" title={card.movedEndpoint}>
            {card.movedEndpoint}
          </span>
          <button type="button" onClick={() => void acceptMove()} className={LINK}>
            Use new address
          </button>
        </p>
      )}
      {open && <CardBody card={card} />}
    </div>
  );
}

/** Skills, auth, endpoint and spec problems: what's behind "Details", and the Add preview. */
export function CardBody({ card }: { card: AgentCardInfo }) {
  const auth = authLine(card);
  return (
    <div className="flex flex-col gap-1.5 py-1 text-xs text-muted-foreground">
      {card.skills.length > 0 && (
        <ul className="flex flex-col gap-1">
          {card.skills.map((skill) => (
            <li key={skill.id}>
              <span className="text-foreground">{skill.name}</span>
              {skill.description && <span> · {skill.description}</span>}
              {skill.examples.length > 0 && <span className="block italic">“{skill.examples[0]}”</span>}
            </li>
          ))}
        </ul>
      )}
      {auth && <p>{auth}</p>}
      {card.endpoint && (
        <p className="selectable min-w-0 truncate font-mono" title={card.endpoint.url}>
          {card.endpoint.url}
        </p>
      )}
      {card.inputModes.length > 0 && <p>Takes {card.inputModes.join(", ")}</p>}
      {card.extendedCard === "needsCredentials" && <p>Shares an extended card once Muon has its credentials</p>}
      {card.extendedCard === "fetched" && <p>Showing its extended card</p>}
      {card.problems.length > 0 && (
        <ul className="flex flex-col">
          {card.problems.map((problem) => (
            <li key={`${problem.path} ${problem.message}`} className={problem.fatal ? "text-foreground" : undefined}>
              <code className="font-mono">{problemLine(problem)}</code>
            </li>
          ))}
        </ul>
      )}
      <p>
        {freshness(card)} from <span className="selectable font-mono">{card.cardUrl}</span>
      </p>
    </div>
  );
}
