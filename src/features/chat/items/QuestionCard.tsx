import { MessageCircleQuestion } from "lucide-react";
import type { QuestionAnswer, QuestionRequest } from "@/lib/protocol";
import type { QuestionState } from "@/store/agents";
import { answerText, firstQuestion } from "./questions";
import { QuestionForm } from "./QuestionForm";

interface QuestionCardProps {
  request: QuestionRequest;
  answers: QuestionAnswer[] | null;
  state: QuestionState;
  /** False once the request is no longer pending (e.g. the agent was stopped). */
  pending: boolean;
}

/** Questions an agent asked with `ask_user`: a form while waiting, then what the user chose. */
export function QuestionCard({ request, answers, state, pending }: QuestionCardProps) {
  if (state === "pending" && pending) return <QuestionForm request={request} />;

  return (
    <div className="flex items-start gap-2.5 text-muted-foreground">
      <MessageCircleQuestion className="mt-1.5 size-4 shrink-0" />
      {state === "answered" && answers ? (
        <dl className="min-w-0 flex-1">
          {request.questions.map((q, i) => {
            const answer = answers.find((a) => a.question === q.question) ?? answers[i];
            return (
              <div key={i} title={q.question} className="flex min-h-7 items-center gap-1.5">
                <dt className="max-w-1/2 shrink-0 truncate">{q.header ?? q.question}</dt>
                <dd className="truncate text-foreground">{answer ? answerText(answer) : "No answer"}</dd>
              </div>
            );
          })}
        </dl>
      ) : (
        <span className="flex min-h-7 min-w-0 items-center">
          <span className="truncate">
            {state === "skipped" ? "Skipped" : "Not answered"} · {firstQuestion(request)}
          </span>
        </span>
      )}
    </div>
  );
}
