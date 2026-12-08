import { CircleCheck, Clock } from "lucide-react";
import { memo, useEffect, useMemo, useRef, type ComponentProps, type ReactNode } from "react";
import { Collapse } from "@/components/Collapse";
import { ContextMenuFor } from "@/components/ContextMenuFor";
import { useSeenKeys } from "@/hooks/use-seen-keys";
import { useStickToBottom } from "@/hooks/use-stick-to-bottom";
import type { AgentInfo, MemberId, Participant, ProjectId } from "@/lib/protocol";
import { isActive, type AgentState, type TranscriptItem } from "@/store/agents";
import type { Citation } from "@/store/citations";
import { useFocus } from "@/store/focus";
import { arrive, fadeIn, sendIn } from "@/lib/motion";
import { copyText } from "@/lib/os";
import { cn, scrollBehavior } from "@/lib/utils";
import { formatDuration } from "@/features/agents/format";
import { isPinnedWidget, isShownAsWidget } from "@/features/widgets/item";
import { WidgetView } from "@/features/widgets/WidgetView";
import { ExternalMessageRow } from "@/features/external/ExternalMessageRow";
import { listNames } from "@/features/external/mentions";
import { participantOf } from "@/features/external/reply";
import { useLiveReply } from "@/features/external/store";
import { DiffOriginContext } from "@/features/diffs/origin";
import { FocusRow } from "@/features/file-chat/FocusRow";
import { isShownAsLayoutLine } from "@/features/layouts/item";
import { LayoutSuggestionRow } from "@/features/layouts/LayoutSuggestionRow";
import { MessageAuthor, SharedNotice, TurnLoopAvatar } from "@/features/multiplayer/TranscriptPeople";
import { TranscriptPresence } from "@/features/multiplayer/TranscriptPresence";
import { TypingLine } from "@/features/multiplayer/TypingLine";
import { useWrittenByOthers } from "@/features/multiplayer/use-people";
import { NextSteps } from "@/features/next-steps/NextSteps";
import { forkAt, resumeTurn, retryTurn, stopAgent } from "./actions";
import { timeLabel } from "./sent-at";
import { COLUMN, COLUMN_INSET } from "./column";
import { arrivalOf, type Arrival } from "./arrival";
import { itemFacts, transcriptFacts, type ItemFacts } from "./item-facts";
import { CheckpointDivider } from "./items/CheckpointDivider";
import { citedMarkdown } from "./items/citations";
import { CompactedDivider } from "./items/CompactedDivider";
import { HookRow } from "./items/HookRow";
import { MemoryRow } from "./items/MemoryRow";
import { Markdown } from "./items/Markdown";
import { NoticeRow } from "./items/NoticeRow";
import { OutcomeRow } from "./items/OutcomeRow";
import { PermissionCard } from "./items/PermissionCard";
import { QuestionCard } from "./items/QuestionCard";
import { isScheduleCall } from "@/features/schedule/schedule";
import { ScheduleFiredRow } from "@/features/schedule/ScheduleFiredRow";
import { ReminderFiredRow } from "@/features/schedule/ReminderFiredRow";
import { ProblemRow } from "@/features/problems/ProblemRow";
import { TerminalSharedRow } from "@/features/processes/terminal/TerminalSharedRow";
import { ScheduleProposalCard } from "@/features/schedule/ScheduleProposalCard";
import { McpServerProposalCard } from "@/features/mcp-add/McpServerProposalCard";
import { isAskUserCall } from "./items/questions";
import { SubagentCard } from "./items/SubagentCard";
import { ThinkingRow } from "./items/ThinkingRow";
import { ToolRow } from "./items/ToolRow";
import { UserMessage } from "./items/UserMessage";
import { LiveLine } from "./LiveLine";
import { PendingMessages } from "./PendingMessages";
import { transcriptPlaces } from "./sideline/peers";
import { SidelineFrame } from "./sideline/SidelineFrame";
import { entryRuns, runKey } from "./step-runs";
import { CollapsedSteps } from "./tidy/CollapsedSteps";
import { groupContaining, isCollapseCall, type TranscriptEntry } from "./tidy/groups";
import { openKey, useTidy } from "./tidy/store";
import { useTidyTranscript } from "./tidy/use-tidy-transcript";

/** How long a folded group takes to open, before scrolling to a step inside it. */
const GROUP_OPEN_MS = 200;

export function Transcript({ agent }: { agent: AgentState }) {
  const last = agent.transcript.at(-1);
  // A streaming external reply grows outside the transcript.
  const liveReply = useLiveReply(last?.kind === "external" && last.status === "replying" ? last.messageId : "");
  const scrollRef = useStickToBottom<HTMLDivElement>(
    `${agent.transcript.length}:${lengthOf(last)}:${liveReply.length}:${agent.status}:${agent.queued.length}`,
    agent.info.id,
    // Sending (a message, a mention, or one queued while it works) docks at the bottom.
    `${sentCount(agent.transcript)}:${agent.queued.length}`,
  );
  const facts = useMemo(() => transcriptFacts(agent), [agent]);
  const entries = useTidyTranscript(agent);
  const places = useMemo(() => transcriptPlaces(entries), [entries]);
  const shown = entries.filter((e) => e.kind === "group" || isShown(e.item));
  useScrollToFocusedItem(scrollRef, agent.info.id, entries);
  const arrivalFor = useArrivals(agent, entries);
  // Rows get only stable values (the item, the agent's info, plain facts), so a streamed delta
  // re-renders just the row it grew.
  const renderItem = (item: TranscriptItem, isFirst: boolean) => (
    <Item item={item} info={agent.info} everJoined={agent.everJoined} isFirst={isFirst} {...itemFacts(item, facts)} />
  );
  const renderEntry = (entry: TranscriptEntry, i: number) =>
    entry.kind === "item" ? (
      <Row key={entry.item.key} itemKey={entry.item.key} arrival={arrivalFor(entry.item.key, entry.item)} spaced={entry.item.kind === "user" && i > 0}>
        {renderItem(entry.item, i === 0)}
      </Row>
    ) : (
      <Row key={entry.group.key} itemKey={entry.group.key} arrival={arrivalFor(entry.group.key)}>
        <CollapsedSteps agentId={agent.info.id} group={entry.group}>
          <EntryRuns
            entries={entry.group.items.filter(isShown).map((item) => ({ kind: "item", item }))}
            renderEntry={(folded) =>
              folded.kind === "item" && (
                <Row key={folded.item.key} itemKey={folded.item.key} arrival={null}>
                  {renderItem(folded.item, false)}
                </Row>
              )
            }
          />
        </CollapsedSteps>
      </Row>
    );

  return (
    <SidelineFrame agent={agent} scrollRef={scrollRef}>
      {/* A classic scrollbar takes room on both sides, so the column stays centered under the composer.
          Its foot fades out over the bottom padding instead of ending in a hard line above whatever
          sits below (pinned items, processes, tasks, the composer); scrolled to the end, nothing is faded. */}
      <div
        ref={scrollRef}
        className="min-h-0 min-w-0 flex-1 overflow-y-auto [mask-image:linear-gradient(to_bottom,black_calc(100%-2rem),transparent)] [scrollbar-gutter:stable_both-edges]"
      >
        <div className={COLUMN}>
          <div className={cn(COLUMN_INSET, "flex flex-col gap-7 py-8")}>
            <EntryRuns entries={shown} renderEntry={renderEntry} />
            <NextSteps agent={agent} />
            {isActive(agent.status) && <LiveLine agent={agent} />}
            <PendingMessages agent={agent} />
            <TypingLine projectId={agent.info.projectId} threadId={agent.info.rootId} />
          </div>
        </div>
      </div>
      <TranscriptPresence agentId={agent.info.id} scrollRef={scrollRef} places={places} />
    </SidelineFrame>
  );
}

interface EntryRunsProps {
  entries: readonly TranscriptEntry[];
  /** Renders one entry; `i` is its index among all the entries. */
  renderEntry: (entry: TranscriptEntry, i: number) => ReactNode;
}

/** The entries, with each run of one-line steps drawn as one close-set block. */
function EntryRuns({ entries, renderEntry }: EntryRunsProps) {
  let i = 0;
  return entryRuns(entries).map((run) => {
    if (run.kind === "single") return renderEntry(run.entry, i++);
    return (
      <div key={runKey(run)} className="flex flex-col gap-2.5">
        {run.entries.map((entry) => renderEntry(entry, i++))}
      </div>
    );
  });
}

interface RowProps {
  /** Measured by the sideline and found by `focusTranscriptItem`. */
  itemKey: string;
  /** How it enters, when it arrived live; null when it was already there. */
  arrival: Arrival | null;
  /** A user message after the first sets its turn apart. */
  spaced?: boolean;
  children: ReactNode;
}

const ENTRANCES: Record<Arrival, (el: HTMLElement | null) => void> = { send: sendIn, settle: fadeIn, arrive };

function Row({ itemKey, arrival, spaced, children }: RowProps) {
  return (
    <div
      ref={arrival ? ENTRANCES[arrival] : undefined}
      data-item-key={itemKey}
      className={cn("flex flex-col rounded-lg transition-colors duration-700", spaced && "mt-6")}
    >
      {children}
    </div>
  );
}

/**
 * How each row enters. Items already there when the transcript opens stay still; ones arriving
 * live ease in. Decided once per row, so a later render can't swap its ref and replay it.
 */
function useArrivals(agent: AgentState, entries: readonly TranscriptEntry[]): (key: string, item?: TranscriptItem) => Arrival | null {
  const seen = useSeenKeys([...agent.transcript.map((i) => i.key), ...groupKeys(entries)], agent.info.id);
  const memo = useRef<{ agentId: string; arrivals: Map<string, Arrival>; queuedTexts: Set<string> } | null>(null);
  if (memo.current?.agentId !== agent.info.id) memo.current = { agentId: agent.info.id, arrivals: new Map(), queuedTexts: new Set() };
  const { arrivals, queuedTexts } = memo.current;
  // Every text queued so far: a queued message leaves the queue a moment before it shows as a
  // user message, so the queue as it stands can't say where a message came from.
  for (const message of agent.queued) queuedTexts.add(message.text);
  return (key, item) => {
    if (seen.has(key)) return null;
    let arrival = arrivals.get(key);
    if (!arrival) arrivals.set(key, (arrival = item ? arrivalOf(item, agent.info.kind, queuedTexts) : "arrive"));
    return arrival;
  };
}

function groupKeys(entries: readonly TranscriptEntry[]): string[] {
  return entries.flatMap((e) => (e.kind === "group" ? [e.group.key] : []));
}

interface ItemProps extends ItemFacts {
  item: TranscriptItem;
  info: AgentInfo;
  /** Everyone who joined the thread, to name external participants. */
  everJoined: Record<string, Participant>;
  isFirst: boolean;
}

/** A person's message: yours on the right, someone else's on the left. */
function PersonsMessage({ projectId, by, ...props }: ComponentProps<typeof UserMessage> & { projectId: ProjectId; by: MemberId | undefined }) {
  const fromOthers = useWrittenByOthers(projectId, by);
  return <UserMessage {...props} fromOthers={fromOthers} />;
}

const Item = memo(function Item({ item, info, everJoined, isFirst, ...facts }: ItemProps) {
  const id = info.id;
  switch (item.kind) {
    case "user": {
      const canBranch = info.kind !== "subagent" && facts.canBranch;
      return (
        <>
          <PersonsMessage
            agentId={id}
            projectId={info.projectId}
            by={item.by}
            at={item.at}
            text={item.text}
            attachments={item.attachments}
            skills={item.skills}
            label={info.kind === "subagent" ? (isFirst ? "Task" : "Resumed") : undefined}
            author={<MessageAuthor projectId={info.projectId} agentId={id} by={item.by} />}
            onBranch={canBranch ? () => void forkAt(id, item.turn - 1) : undefined}
          />
          <TurnLoopAvatar projectId={info.projectId} agentId={id} turn={item.turn} />
        </>
      );
    }
    case "text":
      // Same tree whether or not it's the answer, so the text never remounts when the turn ends.
      return (
        <AnswerFrame
          agentId={id}
          isAnswer={facts.isAnswer}
          label={info.kind === "subagent" ? "Report" : "Answer"}
          question={facts.question}
        >
          <DiffOriginContext value={{ itemKey: item.key, text: item.text }}>
            <AssistantText text={item.text} citations={item.citations} at={item.at} />
          </DiffOriginContext>
        </AnswerFrame>
      );
    case "thinking":
      return (
        <DiffOriginContext value={{ itemKey: item.key, text: item.text }}>
          <ThinkingRow text={item.text} at={item.at} live={facts.live} />
        </DiffOriginContext>
      );
    case "tool":
      return item.call.childAgentId ? (
        <SubagentCard
          agentId={item.call.childAgentId}
          fallbackTitle={item.call.title}
          run={facts.run}
        />
      ) : (
        <ToolRow call={item.call} result={item.result} />
      );
    case "permission":
      return (
        <PermissionCard
          agentId={id}
          projectId={info.projectId}
          options={info.options}
          request={item.request}
          decision={item.decision}
          pending={facts.pending}
        />
      );
    case "question":
      return (
        <QuestionCard
          request={item.request}
          answers={item.answers}
          state={item.state}
          pending={facts.pending}
        />
      );
    case "checkpoint":
      return <CheckpointDivider agentId={id} turn={item.turn} sha={item.sha} />;
    case "focus":
    case "discarded":
      return <FocusRow threadId={info.rootId} path={item.path} discarded={item.kind === "discarded"} />;
    case "compacted":
      return (
        <CompactedDivider
          summary={item.summary}
          reason={item.reason}
          clearedOutputs={item.clearedOutputs}
          savedTokens={item.savedTokens}
        />
      );
    case "notice":
      return (
        <NoticeRow
          message={item.message}
          approvalsIn={item.approvals ? info.projectId : undefined}
          retryAt={facts.retryAt}
          onRetry={facts.canRetry ? () => void retryTurn(id) : undefined}
          onResume={facts.canResume ? () => void resumeTurn(id) : undefined}
        />
      );
    case "hook":
      return <HookRow run={item} />;
    case "turnEnd":
      return (
        <div className="flex items-center gap-2 text-sm text-muted-foreground">
          <CircleCheck className="size-4 shrink-0 text-status-done" />
          Turn {item.turn} done · {formatDuration(item.ms)}
        </div>
      );
    case "outcome":
      return <OutcomeRow outcome={item.outcome} />;
    case "scheduleProposal":
      return (
        <ScheduleProposalCard projectId={info.projectId} proposal={item.proposal} state={item.state} threadId={item.threadId} recurringId={item.recurringId} />
      );
    case "mcpServerProposal":
      return <McpServerProposalCard projectId={info.projectId} proposal={item.proposal} state={item.state} addedAs={item.addedAs} />;
    case "scheduleFired":
      return <ScheduleFiredRow reason={item.reason} origin={item.origin} />;
    case "reminder":
      return <ReminderFiredRow message={item.message} />;
    case "problem":
      return <ProblemRow report={item.report} />;
    case "memory":
      return <MemoryRow projectId={info.projectId} change={item} />;
    case "terminalShared":
      return <TerminalSharedRow processId={item.processId} shared={item.shared} />;
    case "layout":
      return <LayoutSuggestionRow agentId={id} projectId={info.projectId} item={item} />;
    case "widget":
      return <WidgetView agentId={id} item={item} />;
    case "mention": {
      const to = item.to.map((p) => participantOf(everJoined, p));
      return (
        <UserMessage
          agentId={id}
          at={item.at}
          text={item.text}
          attachments={item.attachments}
          label={`To ${listNames(to.map((p) => p.name))}`}
          mentions={to}
        />
      );
    }
    case "turnPaused":
    case "turnTakenOver":
    case "waitingForBudget":
    case "scheduleRunMissed":
      return <SharedNotice projectId={info.projectId} agentId={id} item={item} />;
    case "external":
      return (
        <ExternalMessageRow
          agentId={id}
          participant={participantOf(everJoined, item.participantId)}
          reply={item}
          onStop={() => void stopAgent(id)}
        />
      );
  }
});

/**
 * Prose, and when it answers its turn, a reply line above it tying it to the question, like a
 * reply in a chat app. The line eases in once the turn ends; the text itself doesn't move or
 * change, so a streamed answer never jumps into a different look.
 */
function AnswerFrame({ agentId, isAnswer, label, question, children }: AnswerFrameProps) {
  const goToQuestion = question ? () => useFocus.getState().focusTranscriptItem(agentId, question.key) : undefined;
  return (
    <div>
      <Collapse open={isAnswer}>
        <div className="flex items-end gap-1.5 pb-1.5 pl-1.5 text-xs">
          {/* The reply line: from the quote down to the answer's first line. */}
          <span aria-hidden className="mb-[-6px] h-3.5 w-4 shrink-0 rounded-tl-lg border-t-[1.5px] border-l-[1.5px] border-border" />
          <CircleCheck aria-hidden className="size-3.5 shrink-0 text-status-done" />
          <span className="shrink-0 font-medium text-status-done">{label}</span>
          {question && goToQuestion && (
            <button
              type="button"
              onClick={goToQuestion}
              title="Go to the question"
              className="min-w-0 truncate text-muted-foreground underline decoration-muted-foreground/40 decoration-dotted underline-offset-4 hover:text-foreground hover:decoration-current"
            >
              {firstLine(question.text)}
            </button>
          )}
        </div>
      </Collapse>
      {children}
    </div>
  );
}

interface AnswerFrameProps {
  agentId: string;
  isAnswer: boolean;
  label: string;
  question: { key: string; text: string } | null;
  children: ReactNode;
}

function firstLine(text: string): string {
  return text.trim().split("\n")[0] || "Your message";
}

/** The agent's prose, with what it cites: copyable as it reads, or as the Markdown it was written in. */
function AssistantText({ text, citations, at }: { text: string; citations?: Citation[]; at: number }) {
  const shown = useMemo(() => citedMarkdown(text, citations), [text, citations]);
  const menu = (el: HTMLElement) => {
    const plain = el.innerText;
    return [
      [{ label: timeLabel("Written", at), icon: Clock, disabled: true }],
      [
        { label: "Copy text", onSelect: () => copyText(plain) },
        { label: "Copy as Markdown", onSelect: () => copyText(text) },
      ],
    ];
  };
  return (
    <ContextMenuFor items={menu}>
      <div className="min-w-0">
        <Markdown text={shown} />
      </div>
    </ContextMenuFor>
  );
}

/**
 * Scrolls to and briefly highlights the item a timeline row pointed at. A step folded into a
 * group opens the group first, and is scrolled to once it has opened.
 */
function useScrollToFocusedItem(
  scrollRef: React.RefObject<HTMLDivElement | null>,
  agentId: string,
  entries: readonly TranscriptEntry[],
) {
  const focus = useFocus((s) => s.transcriptItem);
  const handled = useRef(0);
  // Read when a request arrives; streaming changes the entries far more often than requests come.
  const entriesRef = useRef(entries);
  useEffect(() => {
    entriesRef.current = entries;
  });
  useEffect(() => {
    if (!focus || focus.n === handled.current || focus.target.agentId !== agentId) return;
    handled.current = focus.n;
    const { key } = focus.target;
    const group = groupContaining(entriesRef.current, key);
    const tidy = useTidy.getState();
    const opening = group !== null && !tidy.open.has(openKey(agentId, group.key));
    if (!opening) return flash(scrollRef.current, key);
    tidy.setOpen(agentId, group.key, true);
    let unflash: (() => void) | undefined;
    const id = setTimeout(() => (unflash = flash(scrollRef.current, key)), GROUP_OPEN_MS);
    return () => {
      clearTimeout(id);
      unflash?.();
    };
  }, [focus, agentId, scrollRef]);
}

/** Scrolls an item to the middle and highlights it for a moment; returns how to cut that short. */
function flash(container: HTMLElement | null, key: string): (() => void) | undefined {
  const el = container?.querySelector<HTMLElement>(`[data-item-key="${key}"]`);
  if (!el) return;
  el.scrollIntoView({ block: "center", behavior: scrollBehavior() });
  el.classList.add("bg-accent");
  const id = setTimeout(() => el.classList.remove("bg-accent"), 1200);
  return () => {
    clearTimeout(id);
    el.classList.remove("bg-accent");
  };
}

/**
 * `ask_user`, `show_widget` and `suggest_layout` rows are left out (their question card, widget or
 * layout line stands for them), pinned widgets show in the pinned bar, and a `collapse_steps` call
 * shows as the group it made.
 */
function isShown(item: TranscriptItem): boolean {
  if (isPinnedWidget(item) || isShownAsWidget(item) || isShownAsLayoutLine(item)) return false;
  return item.kind !== "tool" || !(isAskUserCall(item.call) || isCollapseCall(item.call) || isScheduleCall(item.call));
}

/** Streaming grows the last item without adding new ones; include its size in the scroll key. */
function lengthOf(item: TranscriptItem | undefined): number {
  return item && (item.kind === "text" || item.kind === "thinking") ? item.text.length : 0;
}

/** How many messages the user has sent in this transcript. */
function sentCount(items: readonly TranscriptItem[]): number {
  let n = 0;
  for (const item of items) if (item.kind === "user" || item.kind === "mention") n++;
  return n;
}
