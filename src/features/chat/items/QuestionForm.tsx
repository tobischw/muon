import { Check, MessageCircleQuestion } from "lucide-react";
import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { api } from "@/lib/api";
import type { Question, QuestionAnswer, QuestionRequest } from "@/lib/protocol";
import { cn } from "@/lib/utils";
import { EMPTY_CHOICE, isAnswered, nextUnanswered, pageAfterPick, pickOption, toAnswer, type Choice } from "./question-draft";
import { parseOptionLabel } from "./questions";

/**
 * The pending questions: pick options (or write your own), then submit or skip. Several questions
 * show one at a time, with a tab per question that says which are answered.
 */
export function QuestionForm({ request }: { request: QuestionRequest }) {
  const { questions } = request;
  const [choices, setChoices] = useState<Choice[]>(() => questions.map(() => EMPTY_CHOICE));
  const [page, setPage] = useState(0);
  const [sending, setSending] = useState(false);
  const cardRef = useRef<HTMLDivElement>(null);
  const paged = questions.length > 1;
  const last = page === questions.length - 1;
  const complete = questions.every((_, i) => isAnswered(choices[i]));

  // Each question takes the keyboard as it's shown, unless the user is typing somewhere.
  useEffect(() => {
    if (document.activeElement?.closest("input, textarea, [contenteditable='true']")) return;
    cardRef.current?.querySelector<HTMLElement>("[data-option]")?.focus({ preventScroll: true });
  }, [page]);

  const pick = (index: number) => {
    const next = choices.map((c, i) => (i === page ? pickOption(c, questions[page], index) : c));
    setChoices(next);
    setPage(pageAfterPick(questions[page], next, page, index));
  };
  const setOther = (other: string) => setChoices((prev) => prev.map((c, i) => (i === page ? { ...c, other } : c)));
  const goTo = (to: number) => setPage(Math.max(0, Math.min(questions.length - 1, to)));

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
  // Not ready yet: show the first question still open instead.
  const submit = () => {
    if (!complete) return goTo(nextUnanswered(choices, page) ?? page);
    if (!sending) void send(questions.map((q, i) => toAnswer(q, choices[i])));
  };

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const card = cardRef.current;
    if (!card) return;
    const target = e.target as HTMLElement;
    const typing = target.tagName === "INPUT";
    if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      submit();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const stops = Array.from(card.querySelectorAll<HTMLElement>("[data-option], input"));
      const next = stops.indexOf(target) + (e.key === "ArrowDown" ? 1 : -1);
      stops[Math.max(0, Math.min(stops.length - 1, next))]?.focus();
    } else if (paged && !typing && (e.key === "ArrowLeft" || e.key === "ArrowRight")) {
      e.preventDefault();
      goTo(page + (e.key === "ArrowRight" ? 1 : -1));
    } else if (/^[1-9]$/.test(e.key) && !typing && !e.metaKey && !e.ctrlKey && !e.altKey) {
      const index = Number(e.key) - 1;
      if (index > questions[page].options.length) return;
      e.preventDefault();
      pick(index);
    }
  };

  const hint = paged ? "1–9 to pick · ←→ between questions · ⌘↵ to submit" : "1–9 to pick · ⌘↵ to submit";
  return (
    <div ref={cardRef} onKeyDown={onKeyDown} className="flex flex-col gap-4 rounded-lg border p-3">
      <div className="flex items-center gap-2 text-sm font-medium text-status-waiting">
        <MessageCircleQuestion className="size-4 shrink-0" />
        {paged ? `${questions.length} questions for you` : "A question for you"}
      </div>
      {paged && <QuestionTabs questions={questions} choices={choices} page={page} onSelect={goTo} />}
      <QuestionField
        key={page}
        index={page}
        question={questions[page]}
        choice={choices[page]}
        onPick={pick}
        onOtherChange={setOther}
      />
      <div className="flex items-center gap-2">
        {paged && !last && !complete ? (
          <Button size="sm" onClick={() => goTo(page + 1)}>
            Next
          </Button>
        ) : (
          <Button size="sm" onClick={submit} disabled={!complete || sending}>
            Submit
          </Button>
        )}
        {paged && page > 0 && (
          <Button size="sm" variant="ghost" onClick={() => goTo(page - 1)}>
            Back
          </Button>
        )}
        <Button size="sm" variant="ghost" onClick={() => void send(null)} disabled={sending}>
          Skip
        </Button>
        <span className="ml-auto text-xs text-muted-foreground">{hint}</span>
      </div>
    </div>
  );
}

interface QuestionTabsProps {
  questions: readonly Question[];
  choices: readonly Choice[];
  page: number;
  onSelect: (page: number) => void;
}

/** One tab per question, named by its header (or its number), checked once it's answered. */
function QuestionTabs({ questions, choices, page, onSelect }: QuestionTabsProps) {
  return (
    <div role="tablist" aria-label="Questions" className="flex flex-wrap items-center gap-1">
      {questions.map((q, i) => {
        const done = isAnswered(choices[i]);
        return (
          <button
            key={i}
            type="button"
            role="tab"
            aria-selected={i === page}
            tabIndex={-1}
            onClick={() => onSelect(i)}
            className={cn(
              "flex items-center gap-1 rounded-md px-2 py-0.5 text-xs transition-colors",
              i === page ? "bg-accent text-foreground" : "text-muted-foreground hover:text-foreground",
            )}
          >
            {done ? <Check aria-label="Answered" className="size-3 text-status-done" /> : <span className="tabular-nums">{i + 1}</span>}
            {q.header && <span className="max-w-32 truncate">{q.header}</span>}
          </button>
        );
      })}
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
