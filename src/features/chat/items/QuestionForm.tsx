import { Check, MessageCircleQuestion } from "lucide-react";
import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { api } from "@/lib/api";
import type { Question, QuestionAnswer, QuestionRequest } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { parseOptionLabel } from "./questions";

/** One question's draft answer: chosen option labels, plus the user's own text when "Other…" is on. */
interface Choice {
  selected: string[];
  otherOn: boolean;
  other: string;
}

const EMPTY: Choice = { selected: [], otherOn: false, other: "" };

/** The pending questions: pick options (or write your own), then submit or skip. */
export function QuestionForm({ request }: { request: QuestionRequest }) {
  const { questions } = request;
  const [choices, setChoices] = useState<Choice[]>(() => questions.map(() => EMPTY));
  const [sending, setSending] = useState(false);
  const cardRef = useRef<HTMLDivElement>(null);
  const complete = questions.every((_, i) => isAnswered(choices[i]));

  // Take the keyboard unless the user is typing somewhere.
  useEffect(() => {
    if (document.activeElement?.closest("input, textarea, [contenteditable='true']")) return;
    cardRef.current?.querySelector<HTMLElement>("[data-option]")?.focus({ preventScroll: true });
  }, []);

  const pick = (qi: number, index: number) =>
    setChoices((prev) => prev.map((c, i) => (i === qi ? pickOption(c, questions[qi], index) : c)));
  const setOther = (qi: number, other: string) =>
    setChoices((prev) => prev.map((c, i) => (i === qi ? { ...c, other } : c)));

  const send = async (answers: QuestionAnswer[] | null) => {
    setSending(true);
    try {
      await api.answerQuestion(request.id, answers);
    } catch (err) {
      toast.error("Couldn't send your answer", { description: String(err) });
    } finally {
      setSending(false);
    }
  };
  const submit = () => {
    if (complete && !sending) void send(questions.map((q, i) => toAnswer(q, choices[i])));
  };

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const card = cardRef.current;
    if (!card) return;
    const target = e.target as HTMLElement;
    if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      submit();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const stops = Array.from(card.querySelectorAll<HTMLElement>("[data-option], input"));
      const next = stops.indexOf(target) + (e.key === "ArrowDown" ? 1 : -1);
      stops[Math.max(0, Math.min(stops.length - 1, next))]?.focus();
    } else if (/^[1-9]$/.test(e.key) && target.tagName !== "INPUT" && !e.metaKey && !e.ctrlKey && !e.altKey) {
      const qi = Number(target.closest<HTMLElement>("[data-question]")?.dataset.question ?? 0);
      const index = Number(e.key) - 1;
      if (index > questions[qi].options.length) return;
      e.preventDefault();
      card.querySelectorAll<HTMLElement>(`[data-question="${qi}"] [data-option]`)[index]?.focus();
      pick(qi, index);
    }
  };

  return (
    <div
      ref={cardRef}
      onKeyDown={onKeyDown}
      className="flex flex-col gap-4 rounded-lg border border-status-waiting/60 bg-status-waiting/5 p-3"
    >
      <div className="flex items-center gap-2 text-sm font-medium text-status-waiting">
        <MessageCircleQuestion className="size-4 shrink-0" />
        {questions.length === 1 ? "A question for you" : `${questions.length} questions for you`}
      </div>
      {questions.map((q, qi) => (
        <QuestionField
          key={qi}
          index={qi}
          question={q}
          choice={choices[qi]}
          onPick={(index) => pick(qi, index)}
          onOtherChange={(text) => setOther(qi, text)}
        />
      ))}
      <div className="flex items-center gap-2">
        <Button size="sm" onClick={submit} disabled={!complete || sending}>
          Submit
        </Button>
        <Button size="sm" variant="ghost" onClick={() => void send(null)} disabled={sending}>
          Skip
        </Button>
        <span className="ml-auto text-xs text-muted-foreground">1–9 to pick · ⌘↵ to submit</span>
      </div>
    </div>
  );
}

interface QuestionFieldProps {
  index: number;
  question: Question;
  choice: Choice;
  /** An option's index; `options.length` is "Other…". */
  onPick: (index: number) => void;
  onOtherChange: (text: string) => void;
}

function QuestionField({ index, question, choice, onPick, onOtherChange }: QuestionFieldProps) {
  const labelId = useId();
  const multi = question.multiSelect;
  return (
    <div data-question={index} className="flex flex-col gap-2">
      <div className="flex items-baseline gap-2">
        {question.header && (
          <span className="shrink-0 rounded-sm bg-muted px-1.5 py-0.5 text-[11px] font-medium text-muted-foreground">
            {question.header}
          </span>
        )}
        <span id={labelId} className="font-medium">
          {question.question}
        </span>
      </div>
      <div role={multi ? "group" : "radiogroup"} aria-labelledby={labelId} className="flex flex-col gap-1.5">
        {question.options.map((option, i) => {
          const { text, recommended } = parseOptionLabel(option.label);
          return (
            <OptionRow
              key={option.label}
              multi={multi}
              checked={choice.selected.includes(option.label)}
              label={text}
              description={option.description}
              recommended={recommended}
              onSelect={() => onPick(i)}
            />
          );
        })}
        <OptionRow multi={multi} checked={choice.otherOn} label="Other…" onSelect={() => onPick(question.options.length)} />
        {choice.otherOn && (
          <Input
            autoFocus
            value={choice.other}
            onChange={(e) => onOtherChange(e.target.value)}
            placeholder="Your answer"
            aria-label={`Your answer to: ${question.question}`}
            className="h-8 bg-background"
          />
        )}
      </div>
    </div>
  );
}

interface OptionRowProps {
  multi: boolean;
  checked: boolean;
  label: string;
  description?: string | null;
  recommended?: boolean;
  onSelect: () => void;
}

export function OptionRow({ multi, checked, label, description, recommended, onSelect }: OptionRowProps) {
  return (
    <button
      type="button"
      role={multi ? "checkbox" : "radio"}
      aria-checked={checked}
      data-option
      onClick={onSelect}
      className={cn(
        "flex w-full items-start gap-2.5 rounded-md border bg-background px-3 py-2 text-left transition-colors outline-none",
        "hover:bg-accent/60 focus-visible:ring-[3px] focus-visible:ring-ring/50",
        checked ? "border-foreground/50" : "border-border",
      )}
    >
      <span
        className={cn(
          "mt-[3px] flex size-4 shrink-0 items-center justify-center border transition-colors",
          multi ? "rounded-[4px]" : "rounded-full",
          checked ? "border-foreground bg-foreground text-background" : "border-muted-foreground/50",
        )}
      >
        {checked && (multi ? <Check className="size-3" strokeWidth={3} /> : <span className="size-1.5 rounded-full bg-background" />)}
      </span>
      <span className="min-w-0 flex-1">
        <span className="flex items-center gap-2">
          {label}
          {recommended && (
            <span className="rounded-sm border px-1.5 text-[11px] leading-4 text-muted-foreground">Recommended</span>
          )}
        </span>
        {description && <span className="block text-sm text-muted-foreground">{description}</span>}
      </span>
    </button>
  );
}

function pickOption(choice: Choice, question: Question, index: number): Choice {
  const isOther = index === question.options.length;
  if (!question.multiSelect) {
    return isOther ? { ...choice, selected: [], otherOn: true } : { ...choice, selected: [question.options[index].label], otherOn: false };
  }
  if (isOther) return { ...choice, otherOn: !choice.otherOn };
  const label = question.options[index].label;
  const selected = choice.selected.includes(label) ? choice.selected.filter((l) => l !== label) : [...choice.selected, label];
  return { ...choice, selected };
}

function isAnswered(choice: Choice): boolean {
  return choice.selected.length > 0 || (choice.otherOn && choice.other.trim() !== "");
}

function toAnswer(question: Question, choice: Choice): QuestionAnswer {
  const other = choice.otherOn ? choice.other.trim() : "";
  return {
    question: question.question,
    // In the order the options were offered, not the order they were clicked.
    selected: question.options.map((o) => o.label).filter((l) => choice.selected.includes(l)),
    other: other || null,
  };
}
