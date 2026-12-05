import { Check, Loader2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { api } from "@/lib/api";
import type { ButtonStyle, WidgetNode } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import type { WidgetRun } from "@/store/agents";
import { performLocal } from "./actions";
import { useWidget } from "./context";
import { widgetIcon } from "./icons";

type ButtonNode = Extract<WidgetNode, { type: "button" }>;

/** How long a `send` button rests after sending, so a double click doesn't send twice. */
const SEND_REST_MS = 1500;

export function WidgetButton({ node }: { node: ButtonNode }) {
  const { agentId } = useWidget();
  const { action } = node;
  switch (action.kind) {
    case "run":
      return <RunButton node={node} command={action.command} />;
    case "send":
      return <SendButton node={node} message={action.message} />;
    case "submit":
      return <SubmitButton label={node.label} style={node.style} icon={node.icon} />;
    default:
      return <ActionButton label={node.label} style={node.style} icon={node.icon} onClick={() => performLocal(agentId, action)} />;
  }
}

const VARIANT: Record<ButtonStyle, "default" | "outline" | "ghost"> = {
  primary: "default",
  secondary: "outline",
  ghost: "ghost",
};

interface ActionButtonProps {
  label: string;
  style: ButtonStyle | null;
  icon: string | null;
  onClick: () => void;
  busy?: boolean;
  disabled?: boolean;
  /** Shown instead of the named icon, e.g. a check once done. */
  done?: boolean;
}

function ActionButton({ label, style, icon, onClick, busy = false, disabled = false, done = false }: ActionButtonProps) {
  const { compact } = useWidget();
  const Icon = widgetIcon(icon);
  return (
    <Button size={compact ? "xs" : "sm"} variant={VARIANT[style ?? "secondary"]} onClick={onClick} disabled={busy || disabled} className="w-fit">
      {busy ? <Loader2 className="animate-spin" /> : done ? <Check /> : Icon && <Icon />}
      {label}
    </Button>
  );
}

/** Runs a command in the thread's worktree; spins until its result arrives, then shows it beside the button. */
function RunButton({ node, command }: { node: ButtonNode; command: string }) {
  const { agentId, widget, runs } = useWidget();
  const result = runs[command];
  // The result showing when the run started; running until a new one replaces it.
  const [started, setStarted] = useState<{ before: WidgetRun | undefined } | null>(null);
  const running = started !== null && result === started.before;

  const run = () => {
    setStarted({ before: result });
    api.runWidgetCommand(agentId, widget.id, command).catch((err: unknown) => {
      setStarted(null);
      toast.error("Couldn't run the command", { description: String(err) });
    });
  };

  return (
    <span className="inline-flex max-w-full min-w-0 items-center gap-2.5">
      <ActionButton label={node.label} style={node.style} icon={node.icon} onClick={run} busy={running} />
      {!running && result && <RunResult run={result} />}
    </span>
  );
}

function RunResult({ run }: { run: WidgetRun }) {
  return (
    <span title={run.summary} className={cn("inline-flex min-w-0 items-center gap-1 text-xs", run.ok ? "text-muted-foreground" : "text-status-failed")}>
      {run.ok ? <Check className="size-3.5 shrink-0 text-status-done" /> : <X className="size-3.5 shrink-0" />}
      <span className="truncate font-mono">{run.summary}</span>
    </span>
  );
}

function SendButton({ node, message }: { node: ButtonNode; message: string }) {
  const { agentId } = useWidget();
  const [resting, setResting] = useState(false);
  useEffect(() => {
    if (!resting) return;
    const id = setTimeout(() => setResting(false), SEND_REST_MS);
    return () => clearTimeout(id);
  }, [resting]);

  const send = () => {
    setResting(true);
    api.sendMessage(agentId, message).catch((err: unknown) => toast.error("Couldn't send", { description: String(err) }));
  };
  return <ActionButton label={node.label} style={node.style} icon={node.icon} onClick={send} disabled={resting} />;
}

/** Sends the widget's inputs; reads "Sent" once they're in. */
export function SubmitButton({ label, style, icon }: Pick<ActionButtonProps, "label" | "style" | "icon">) {
  const { submit, submitState } = useWidget();
  const sent = submitState === "sent";
  return (
    <ActionButton
      label={sent ? "Sent" : label}
      style={style}
      icon={icon}
      onClick={submit}
      busy={submitState === "sending"}
      disabled={sent}
      done={sent}
    />
  );
}
