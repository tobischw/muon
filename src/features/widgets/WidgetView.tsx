import { Check, Hourglass } from "lucide-react";
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { toast } from "sonner";
import { api } from "@/lib/api";
import type { AgentId, JsonValue } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { TranscriptAgentContext } from "@/features/chat/transcript-agent";
import { WidgetContext, type SubmitState, type WidgetState } from "./context";
import { isWaiting, type WidgetItem } from "./item";
import { Nodes } from "./Nodes";
import { collectValues, hasSubmitButton, inputNodes, type Drafts } from "./values";
import { SubmitButton } from "./WidgetButton";

interface WidgetViewProps {
  agentId: AgentId;
  item: WidgetItem;
  /** Smaller and borderless, for the pinned card, whose border it shares. */
  compact?: boolean;
  /** Whether it can be seen: a collapsed pinned card keeps its widgets mounted, so edits survive. */
  shown?: boolean;
  /** At the end of the header, e.g. the pinned card's dismiss. */
  actions?: ReactNode;
}

/** A small UI an agent showed with `show_widget`. Updates re-render in place; the user's edits survive them by input id. */
export function WidgetView({ agentId, item, compact = false, shown = true, actions }: WidgetViewProps) {
  const { widget, submitted, runs } = item;
  const [drafts, setDrafts] = useState<Drafts>({});
  const [sending, setSending] = useState(false);
  const waiting = isWaiting(item);
  const hasInputs = inputNodes(widget.body).length > 0;
  const readOnly = submitted !== null;
  const ref = useFocusFirstInput(waiting && shown);

  const submit = () => {
    if (sending || readOnly) return;
    setSending(true);
    api
      .submitWidget(agentId, widget.id, collectValues(widget.body, drafts))
      .catch((err: unknown) => toast.error("Couldn't send", { description: String(err) }))
      .finally(() => setSending(false));
  };
  const submitState: SubmitState = readOnly ? "sent" : sending ? "sending" : "idle";

  const state: WidgetState = {
    agentId,
    widget,
    runs,
    raw: (id) => (submitted ? submitted[id] : drafts[id]),
    setValue: (id: string, value: JsonValue) => setDrafts((prev) => ({ ...prev, [id]: value })),
    readOnly,
    submit,
    submitState,
    compact,
  };

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key !== "Enter" || !(e.metaKey || e.ctrlKey) || !hasInputs || readOnly) return;
    e.preventDefault();
    submit();
  };

  return (
    <TranscriptAgentContext value={agentId}>
      <WidgetContext value={state}>
        <section
          ref={ref}
          onKeyDown={onKeyDown}
          aria-label={widget.title ?? "Widget"}
          className={cn("flex min-w-0 flex-col", compact ? "group/widget gap-2 px-4 py-2.5" : "gap-3 rounded-lg border p-3")}
        >
          <WidgetHeader title={widget.title} waiting={waiting} sent={readOnly && hasInputs} compact={compact} actions={actions} />
          <Nodes nodes={widget.body} />
          {waiting && hasInputs && !hasSubmitButton(widget.body) && <SubmitButton label="Send" style="primary" icon="send" />}
        </section>
      </WidgetContext>
    </TranscriptAgentContext>
  );
}

interface WidgetHeaderProps {
  title: string | null;
  waiting: boolean;
  sent: boolean;
  compact: boolean;
  actions: ReactNode;
}

function WidgetHeader({ title, waiting, sent, compact, actions }: WidgetHeaderProps) {
  if (!title && !waiting && !sent && !actions) return null;
  const icon = compact ? "size-3" : "size-3.5";
  return (
    <header className={cn("flex min-w-0 items-center gap-2", compact ? "min-h-5 text-[13px]" : "text-sm")}>
      {title && <h3 className="min-w-0 truncate font-medium">{title}</h3>}
      {waiting ? (
        <span className="ml-auto flex shrink-0 items-center gap-1.5 text-xs font-medium text-status-waiting">
          <Hourglass className={icon} />
          Waiting for you
        </span>
      ) : (
        sent && (
          <span className="ml-auto flex shrink-0 items-center gap-1 text-xs text-muted-foreground">
            <Check className={icon} />
            Sent
          </span>
        )
      )}
      {actions && <span className={cn("shrink-0", !waiting && !sent && "ml-auto")}>{actions}</span>}
    </header>
  );
}

const FIRST_INPUT = "[data-widget-input] :is(button, input, textarea, [role='slider'])";

/** A widget waiting for the user takes the keyboard, unless they're typing somewhere. */
function useFocusFirstInput(waiting: boolean) {
  const ref = useRef<HTMLElement>(null);
  useEffect(() => {
    if (!waiting || document.activeElement?.closest("input, textarea, [contenteditable='true']")) return;
    ref.current?.querySelector<HTMLElement>(FIRST_INPUT)?.focus({ preventScroll: true });
  }, [waiting]);
  return ref;
}
