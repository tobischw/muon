// Helpers for the `ask_user` tool: questions an agent asks the user. Pure.
import type { QuestionAnswer, QuestionRequest, ToolCall } from "@/lib/protocol";

/** The tool row an `ask_user` call starts; the question card shows it instead. */
export function isAskUserCall(call: ToolCall): boolean {
  return call.name === "ask_user";
}

const RECOMMENDED = /\s*\(recommended\)\s*$/i;

/** An option label without its "(recommended)" suffix, and whether it had one. */
export function parseOptionLabel(label: string): { text: string; recommended: boolean } {
  return { text: label.replace(RECOMMENDED, ""), recommended: RECOMMENDED.test(label) };
}

/** What the user chose for one question, as one line. */
export function answerText(answer: QuestionAnswer): string {
  const parts = answer.selected.map((label) => parseOptionLabel(label).text);
  if (answer.other) parts.push(answer.other);
  return parts.join(", ");
}

/** The first question, for one-line summaries. */
export function firstQuestion(request: QuestionRequest): string {
  return request.questions[0]?.question ?? "Question";
}
