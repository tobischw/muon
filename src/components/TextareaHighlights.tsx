import { useEffect, useLayoutEffect, useRef, type CSSProperties, type RefObject } from "react";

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

/** A run of the textarea's text, marked when it has a style or class. Marks must add no padding. */
export interface HighlightRun {
  text: string;
  style?: CSSProperties;
  className?: string;
}

interface TextareaHighlightsProps {
  /** The textarea's whole text, in runs. */
  runs: readonly HighlightRun[];
  textareaRef: RefObject<HTMLTextAreaElement | null>;
}

/**
 * Marks parts of a textarea's text, which it can't style itself: a layer just behind it with the
 * same text, laid out the same way, invisible except for the marks (mentions, `/skill` tokens).
 */
export function TextareaHighlights({ runs, textareaRef }: TextareaHighlightsProps) {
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
      {runs.map((run, i) =>
        run.style || run.className ? (
          <span key={i} style={run.style} className={run.className}>
            {run.text}
          </span>
        ) : (
          run.text
        ),
      )}
      {/* A textarea shows a last empty line; a div doesn't without something on it. */}
      {runs.at(-1)?.text.endsWith("\n") && " "}
    </div>
  );
}
