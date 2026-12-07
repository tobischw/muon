import { useMemo } from "react";
import { mentionStyle, participantColor } from "@/features/external/color";
import { splitMentions } from "@/features/external/mentions";
import { splitSkillTokens } from "@/features/skills/slash";
import type { Participant } from "@/lib/protocol";
import { LinkedText } from "./media/LinkedText";
import { parseMessage } from "./message-text";

type Mentioned = Pick<Participant, "id" | "name" | "color">;

interface MessageTextProps {
  text: string;
  /** External agents the message is sent to; their mentions are marked. */
  mentions?: readonly Mentioned[];
  /** Skills the message started with `/name`; those tokens show as chips. */
  skills?: readonly string[];
}

const NO_SKILLS: readonly string[] = [];

/** A user's message: plain text with file paths linked, and their backticks shown as code. */
export function MessageText({ text, mentions = [], skills = NO_SKILLS }: MessageTextProps) {
  const parts = useMemo(() => parseMessage(text), [text]);
  const started = useMemo(() => new Set(skills), [skills]);
  return parts.map((part, i) => {
    switch (part.kind) {
      case "text": {
        // Text after inline code continues its line; after a block, a new line starts.
        const startsLine = i === 0 || parts[i - 1].kind === "block";
        return <TextRun key={i} text={part.text} mentions={mentions} skills={started} startsLine={startsLine} />;
      }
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

interface TextRunProps {
  text: string;
  mentions: readonly Mentioned[];
  skills: ReadonlySet<string>;
  startsLine: boolean;
}

/** Plain text with its `/skill` tokens as chips, its mentions marked and file paths linked. */
function TextRun({ text, mentions, skills, startsLine }: TextRunProps) {
  const runs = useMemo(() => splitSkillTokens(text, skills, startsLine), [text, skills, startsLine]);
  return runs.map((run, i) =>
    run.skill ? (
      <span key={i} className="rounded-md border bg-background/60 px-1.5 py-px">
        {run.text}
      </span>
    ) : (
      <MentionedText key={i} text={run.text} mentions={mentions} />
    ),
  );
}

function MentionedText({ text, mentions }: { text: string; mentions: readonly Mentioned[] }) {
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
