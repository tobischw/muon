// The user's draft answers to an `ask_user` card, and which question it shows. Pure.
import type { Question, QuestionAnswer } from "@/lib/protocol";

/** One question's draft answer: chosen option labels, plus the user's own text when "Other…" is on. */
export interface Choice {
  selected: string[];
  otherOn: boolean;
  other: string;
}

export const EMPTY_CHOICE: Choice = { selected: [], otherOn: false, other: "" };

/** Picks option `index` of `question`; `options.length` is "Other…". */
export function pickOption(choice: Choice, question: Question, index: number): Choice {
  const isOther = index === question.options.length;
  if (!question.multiSelect) {
    return isOther ? { ...choice, selected: [], otherOn: true } : { ...choice, selected: [question.options[index].label], otherOn: false };
  }
  if (isOther) return { ...choice, otherOn: !choice.otherOn };
  const label = question.options[index].label;
  const selected = choice.selected.includes(label) ? choice.selected.filter((l) => l !== label) : [...choice.selected, label];
  return { ...choice, selected };
}

export function isAnswered(choice: Choice): boolean {
  return choice.selected.length > 0 || (choice.otherOn && choice.other.trim() !== "");
}

export function toAnswer(question: Question, choice: Choice): QuestionAnswer {
  const other = choice.otherOn ? choice.other.trim() : "";
  return {
    question: question.question,
    // In the order the options were offered, not the order they were clicked.
    selected: question.options.map((o) => o.label).filter((l) => choice.selected.includes(l)),
    other: other || null,
  };
}

/** The first unanswered question after `page`, wrapping around; null once all are answered. */
export function nextUnanswered(choices: readonly Choice[], page: number): number | null {
  for (let step = 1; step <= choices.length; step++) {
    const i = (page + step) % choices.length;
    if (!isAnswered(choices[i])) return i;
  }
  return null;
}

/**
 * Where the card goes after option `index` is picked on `page`. Picking a single-choice option
 * settles that question, so it moves on to the next one still open; a multi-choice pick or
 * "Other…" (which wants typing) stays put.
 */
export function pageAfterPick(question: Question, choices: readonly Choice[], page: number, index: number): number {
  if (question.multiSelect || index === question.options.length) return page;
  return nextUnanswered(choices, page) ?? page;
}
