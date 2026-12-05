import { useMemo } from "react";
import { mentionStyle, participantColor } from "@/features/external/color";
import { splitMentions } from "@/features/external/mentions";
import type { Participant } from "@/lib/protocol";
import { LinkedText } from "./media/LinkedText";
import { parseMessage } from "./message-text";

type Mentioned = Pick<Participant, "id" | "name" | "color">;

interface MessageTextProps {
  text: string;
  /** External agents the message is sent to; their mentions are marked. */
  mentions?: readonly Mentioned[];
}

/** A user's message: plain text with file paths linked, and their backticks shown as code. */
export function MessageText({ text, mentions = [] }: MessageTextProps) {
  const parts = useMemo(() => parseMessage(text), [text]);
  return parts.map((part, i) => {
    switch (part.kind) {
      case "text":
        return <TextRun key={i} text={part.text} mentions={mentions} />;
      case "code":
        return (
          <code key={i} className="rounded border bg-background/60 px-1 py-px font-mono text-[0.875em]">
            {part.text}
          </code>
        );
      case "block":
        return (
          <pre
            key={i}
            data-language={part.language ?? undefined}
            className="my-1.5 overflow-x-auto rounded-lg border bg-background/60 p-3 font-mono text-[13px] leading-relaxed whitespace-pre"
          >
            {part.text}
          </pre>
        );
    }
  });
}

/** Plain text with its mentions marked and file paths linked. */
function TextRun({ text, mentions }: { text: string; mentions: readonly Mentioned[] }) {
  const runs = useMemo(() => splitMentions(text, mentions), [text, mentions]);
  return runs.map((run, i) =>
    run.agent ? (
      <span key={i} style={mentionStyle(participantColor(run.agent))}>
        {run.text}
      </span>
    ) : (
      <LinkedText key={i} text={run.text} />
    ),
  );
}
