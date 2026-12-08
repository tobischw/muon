import { ArrowUp, Loader2 } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type ClipboardEvent, type DragEvent, type KeyboardEvent, type ReactNode } from "react";
import { toast } from "sonner";
import { TextareaHighlights } from "@/components/TextareaHighlights";
import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { REFERENCE_DROP_ATTR, hasPanelDrag, readPanelDrag } from "@/features/workspace/drag";
import { ConsentNotice } from "@/features/external/ConsentNotice";
import { FocusChip } from "@/features/file-chat/FocusChip";
import { useFocusDrafts } from "@/features/file-chat/store";
import { MentionMenu } from "@/features/external/MentionMenu";
import { unacceptedNote } from "@/features/external/card";
import { mentionedAgents, needingConsent } from "@/features/external/mentions";
import { useComposerMentions, type MentionConfig } from "@/features/external/use-composer-mentions";
import { SlashMenu } from "@/features/skills/SlashMenu";
import { useSlashMenu } from "@/features/skills/use-slash-menu";
import { skillOption, type SlashOption } from "@/features/skills/slash";
import type { AgentOptions, AttachmentUpload, ContextUsage, ExternalAgentSummary, MessageMode, SkillInfo } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { useFocus } from "@/store/focus";
import { AttachButton } from "./attachments/AttachButton";
import { COLUMN } from "./column";
import { AttachmentTray } from "./attachments/AttachmentTray";
import { referencedPath } from "./attachments/drop";
import { toUploads } from "./attachments/read";
import { insertReference } from "./attachments/rules";
import { useAttachments, useDraftAttachments } from "./attachments/store";
import { composerMarks } from "./composer-marks";
import { OptionsBar } from "./OptionsBar";
import { MODE_PLACEHOLDER, sendActionFor, type SendAction } from "./send-mode";
import { SteerControls } from "./SteerControls";
import { isScheduleShortcut } from "@/features/schedule/picker";

interface ComposerProps {
  options: AgentOptions;
  onOptionsChange: (options: AgentOptions) => void;
  /** How full the agent's context is, shown next to the model; absent before there's an agent. */
  context?: ContextUsage | null;
  /**
   * Resolves once the message is accepted; the draft and its files are kept if it throws.
   * `shareWith`: external agents it mentions that the user just agreed to share the thread with.
   * `focusFile`: the worktree file the message is about, from the composer's file chip.
   */
  onSend: (
    text: string,
    action: SendAction,
    attachments: AttachmentUpload[],
    shareWith: string[],
    focusFile: string | null,
  ) => Promise<void>;
  /**
   * Accepts files under this key: pasted, picked with the paperclip, or dropped on a
   * `FileDropZone` with the same key around the composer.
   */
  attachKey?: string;
  placeholder: string;
  disabled?: boolean;
  /** A labeled submit button instead of the arrow. */
  submitLabel?: string;
  /** Toast title when sending fails. */
  errorTitle?: string;
  /** A roomier box with larger type, for start screens. */
  large?: boolean;
  /** Controls the draft from outside, e.g. to keep it while the view around it changes. */
  draft?: string;
  onDraftChange?: (text: string) => void;
  /** Extra controls next to the submit button. */
  accessory?: ReactNode;
  /** The agent is working: offer steering, queueing after this turn, or stopping first. */
  steering?: boolean;
  /** Esc in the box while the agent works stops it, as Esc elsewhere does. The draft stays. */
  onStop?: () => void;
  /** Takes focus whenever this changes, e.g. after text is put back into it. */
  focusKey?: number;
  /** External agents to offer after `@`, and asking before a thread is first shared with one. */
  mentions?: MentionConfig;
  /** Skills to offer after `/` at the start of a line (`useOfferedSkills`); their tokens are marked. */
  skills?: readonly SkillInfo[];
  /** Extensions' prompt commands to offer after `/` beside the skills (`useSlashCommands`). */
  slashCommands?: readonly SlashOption[];
  /** Opens the schedule picker on ⌘⇧↵ (new threads only). */
  onSchedule?: () => void;
  /** Where the agent runs: a picker for a new thread, a label for a remote one. After the options. */
  runner?: ReactNode;
  /** Why sending is off for now, e.g. the thread's runner is unreachable. The draft stays editable. */
  blocked?: string | null;
}

const NO_SKILLS: readonly SkillInfo[] = [];
const NO_COMMANDS: readonly SlashOption[] = [];
const NO_AGENTS: readonly ExternalAgentSummary[] = [];

export function Composer({
  options,
  onOptionsChange,
  context,
  onSend,
  placeholder,
  disabled,
  submitLabel,
  errorTitle = "Couldn't send",
  large,
  draft: controlledDraft,
  onDraftChange,
  accessory,
  steering,
  onStop,
  focusKey,
  attachKey,
  mentions,
  skills = NO_SKILLS,
  slashCommands = NO_COMMANDS,
  onSchedule,
  runner,
  blocked = null,
}: ComposerProps) {
  const [ownDraft, setOwnDraft] = useState("");
  const draft = controlledDraft ?? ownDraft;
  const [sending, setSending] = useState(false);
  const [mode, setMode] = useState<MessageMode>("steer");
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const focusRequest = useFocus((s) => (s.input?.target === "composer" ? s.input.n : 0));
  const attachments = useDraftAttachments(attachKey ?? "");
  const addAttachments = useAttachments((s) => s.add);
  const removeAttachments = useAttachments((s) => s.remove);
  const focusFile = useFocusDrafts((s) => (attachKey ? (s.files[attachKey] ?? null) : null));

  useEffect(() => textareaRef.current?.focus(), [focusRequest, focusKey]);

  // Mentioned agents the thread isn't shared with yet, waiting for the user's yes.
  const [consent, setConsent] = useState<{ agents: ExternalAgentSummary[]; action: SendAction } | null>(null);
  const changeDraft = (text: string) => {
    setOwnDraft(text);
    onDraftChange?.(text);
    setConsent(null);
  };
  const mentionMenu = useComposerMentions(mentions, draft, textareaRef, changeDraft);
  // Only one menu opens at a time: `/` at a line start never reads as an `@` mention.
  const slashRows = useMemo(() => [...skills.map(skillOption), ...slashCommands], [skills, slashCommands]);
  const slashMenu = useSlashMenu(slashRows, draft, textareaRef, changeDraft);
  const skillNames = useMemo(() => new Set(skills.map((s) => s.name)), [skills]);
  const trackCaret = () => {
    mentionMenu.trackCaret();
    slashMenu.trackCaret();
  };
  // Attachments a mentioned agent's card says it doesn't take (docs/external-agents.md §10).
  const unaccepted =
    mentions && attachments.length > 0
      ? unacceptedNote(mentionedAgents(draft, mentions.agents), attachments.map((a) => ({ name: a.file.name, type: a.file.type })))
      : null;

  const send = async (action: SendAction = steering ? mode : "steer", shareWith: string[] = []) => {
    const text = draft.trim();
    if ((!text && attachments.length === 0) || sending || disabled || blocked) return;
    const unshared = mentions ? needingConsent(text, mentions.agents, [...mentions.joined, ...shareWith]) : [];
    if (unshared.length > 0) return setConsent({ agents: unshared, action });
    setConsent(null);
    setSending(true);
    try {
      await onSend(text, action, await toUploads(attachments), shareWith, focusFile);
      changeDraft("");
      if (attachKey && focusFile) useFocusDrafts.getState().set(attachKey, null);
      // Only what was sent: files added meanwhile stay for the next message.
      if (attachKey) removeAttachments(attachKey, attachments.map((a) => a.id));
    } catch (err) {
      toast.error(errorTitle, { description: String(err) });
    } finally {
      setSending(false);
    }
  };

  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (slashMenu.onKeyDown(e) || mentionMenu.onKeyDown(e)) return;
    // Typing doesn't stop Esc from stopping the agent: after sending, the focus is usually here.
    if (e.key === "Escape" && steering && onStop && !e.nativeEvent.isComposing) {
      e.preventDefault();
      return onStop();
    }
    if (onSchedule && !e.nativeEvent.isComposing && isScheduleShortcut(e)) {
      e.preventDefault();
      return onSchedule();
    }
    const action = e.nativeEvent.isComposing ? null : sendActionFor(e, mode);
    if (!action) return;
    e.preventDefault();
    void send(steering ? action : "steer");
  };

  const onPaste = (e: ClipboardEvent<HTMLTextAreaElement>) => {
    const files = Array.from(e.clipboardData.files);
    if (!attachKey || files.length === 0) return;
    e.preventDefault();
    addAttachments(attachKey, files);
  };

  // A file dragged from Muon's own tree inserts its path: the agent can read it where it is.
  const onDragOver = (e: DragEvent) => {
    if (!hasPanelDrag(e.dataTransfer)) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "copy";
  };
  const onDrop = (e: DragEvent) => {
    const path = referencedPath(readPanelDrag(e.dataTransfer));
    const textarea = textareaRef.current;
    if (!path || !textarea) return;
    e.preventDefault();
    const next = insertReference(draft, textarea.selectionEnd, path);
    changeDraft(next.text);
    requestAnimationFrame(() => {
      textarea.focus();
      textarea.setSelectionRange(next.cursor, next.cursor);
    });
  };

  const canSend = Boolean(draft.trim() || attachments.length > 0) && !sending && !disabled && !blocked;
  const spinner = <Loader2 className="size-4 animate-spin" />;

  return (
    <div className={cn(COLUMN, "pt-2 pb-4")}>
      <div
        {...{ [REFERENCE_DROP_ATTR]: "" }}
        onDragOver={onDragOver}
        onDrop={onDrop}
        className="relative rounded-2xl border bg-background shadow-xs focus-within:border-ring"
      >
        {slashMenu.menu && (
          <SlashMenu
            options={slashMenu.menu.options}
            active={slashMenu.menu.active}
            onPick={slashMenu.menu.pick}
            onHover={slashMenu.menu.hover}
          />
        )}
        {mentionMenu.menu && (
          <MentionMenu
            options={mentionMenu.menu.options}
            active={mentionMenu.menu.active}
            onPick={mentionMenu.menu.pick}
            onHover={mentionMenu.menu.hover}
          />
        )}
        {consent && (
          <ConsentNotice
            agents={consent.agents}
            onShare={() => void send(consent.action, consent.agents.map((a) => a.id))}
            onCancel={() => setConsent(null)}
          />
        )}
        {attachKey && <FocusChip composerKey={attachKey} />}
        {attachKey && <AttachmentTray attachKey={attachKey} />}
        {unaccepted && <p className="px-4 pt-2 text-xs text-muted-foreground">{unaccepted}</p>}
        {(mentions || skills.length > 0) && (
          <TextareaHighlights runs={composerMarks(draft, mentions?.agents ?? NO_AGENTS, skillNames)} textareaRef={textareaRef} />
        )}
        <Textarea
          ref={textareaRef}
          value={draft}
          onChange={(e) => {
            changeDraft(e.target.value);
            trackCaret();
          }}
          onSelect={trackCaret}
          onKeyDown={onKeyDown}
          onPaste={onPaste}
          placeholder={steering ? MODE_PLACEHOLDER[mode] : placeholder}
          disabled={disabled}
          rows={large ? 4 : 2}
          className={cn(
            // Relative: above the highlights of mentions and skills.
            "relative resize-none border-0 bg-transparent shadow-none focus-visible:ring-0 dark:bg-transparent",
            large ? "max-h-80 min-h-28 px-5 pt-4 text-lg md:text-lg" : "max-h-60 min-h-14 px-4 pt-3 text-base",
          )}
        />
        <div className="@container flex items-center gap-1 px-2 pb-2">
          {attachKey && <AttachButton attachKey={attachKey} disabled={disabled} />}
          <OptionsBar options={options} onChange={onOptionsChange} context={context} />
          {runner}
          <div className="ml-auto flex shrink-0 items-center gap-1">
            {accessory}
            {steering && (
              <SteerControls mode={mode} onModeChange={setMode} onStopAndSend={() => void send("stopAndSend")} canSend={canSend} />
            )}
            {submitLabel ? (
              <Button onClick={() => void send()} disabled={!canSend} className="h-8 rounded-lg">
                {sending && spinner}
                {submitLabel}
              </Button>
            ) : (
              <Button
                size="icon"
                aria-label={blocked ?? "Send"}
                title={blocked ?? undefined}
                onClick={() => void send()}
                disabled={!canSend}
                className="size-8 rounded-lg"
              >
                {sending ? spinner : <ArrowUp className="size-4" />}
              </Button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
