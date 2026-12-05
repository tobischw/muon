import { cn } from "@/lib/utils";
import { tokenLines } from "../shared/tokenize";

export interface CodeViewProps {
  value: string;
  /** A language name or file extension (ts, rust, py, …); others still get strings and comments. */
  language?: string;
  lineNumbers?: boolean;
  className?: string;
}

/** A read-only, lightly highlighted code block (the same view as `<muon-code>`). */
export function CodeView({ value, language, lineNumbers = false, className }: CodeViewProps) {
  return (
    <pre className={cn("m-code", className)} data-line-numbers={lineNumbers ? "" : undefined}>
      <code>
        {tokenLines(value, language).map((tokens, line) => (
          <span key={line} className="m-code-line">
            {tokens.map((token, i) =>
              token.kind === "text" ? token.text : (
                <span key={i} className={`m-tok-${token.kind}`}>
                  {token.text}
                </span>
              ),
            )}
          </span>
        ))}
      </code>
    </pre>
  );
}
