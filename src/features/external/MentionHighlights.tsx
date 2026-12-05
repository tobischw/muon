import { useEffect, useLayoutEffect, useRef, type RefObject } from "react";
import type { ExternalAgentSummary } from "@/lib/protocol";
import { mentionStyle, participantColor } from "./color";
import { splitMentions } from "./mentions";

// The textarea's styles that decide where each character lands.
const MIRRORED = [
  "box-sizing",
  "font-family",
  "font-size",
  "font-weight",
  "font-style",
  "line-height",
  "letter-spacing",
  "word-spacing",
  "text-indent",
  "text-transform",
  "tab-size",
  "white-space",
  "overflow-wrap",
  "word-break",
  "padding-top",
  "padding-right",
  "padding-bottom",
  "padding-left",
];

interface MentionHighlightsProps {
  text: string;
  agents: readonly ExternalAgentSummary[];
  textareaRef: RefObject<HTMLTextAreaElement | null>;
}

/**
 * Marks the mentions in a textarea, which can't style parts of its text: a layer just behind it
 * with the same text, laid out the same way, invisible except for the mentions' marks.
 */
export function MentionHighlights({ text, agents, textareaRef }: MentionHighlightsProps) {
  const layerRef = useRef<HTMLDivElement>(null);

  const sync = () => {
    const textarea = textareaRef.current;
    const layer = layerRef.current;
    if (!textarea || !layer) return;
    const style = getComputedStyle(textarea);
    for (const prop of MIRRORED) layer.style.setProperty(prop, style.getPropertyValue(prop));
    layer.style.top = `${textarea.offsetTop}px`;
    layer.style.left = `${textarea.offsetLeft}px`;
    // The client size leaves out a scrollbar, which narrows the textarea's lines too.
    layer.style.width = `${textarea.clientWidth}px`;
    layer.style.height = `${textarea.clientHeight}px`;
    layer.scrollTop = textarea.scrollTop;
  };

  // After every render: the text may have grown, wrapped or scrolled.
  useLayoutEffect(sync);

  useEffect(() => {
    const textarea = textareaRef.current;
    if (!textarea) return;
    const observer = new ResizeObserver(sync);
    observer.observe(textarea);
    textarea.addEventListener("scroll", sync);
    return () => {
      observer.disconnect();
      textarea.removeEventListener("scroll", sync);
    };
    // `sync` reads only refs, so the first one stays current.
  }, [textareaRef]);

  return (
    <div ref={layerRef} aria-hidden className="pointer-events-none absolute overflow-hidden text-transparent select-none">
      {splitMentions(text, agents).map((part, i) =>
        part.agent ? (
          <span key={i} style={mentionStyle(participantColor(part.agent))}>
            {part.text}
          </span>
        ) : (
          part.text
        ),
      )}
      {/* A textarea shows a last empty line; a div doesn't without something on it. */}
      {text.endsWith("\n") && " "}
    </div>
  );
}
