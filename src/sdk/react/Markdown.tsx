import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { cn } from "@/lib/utils";
import { openLink } from "../shared/runtime";

// Muon's chat markdown (features/chat/items/Markdown.tsx) without the parts that need the app:
// file links, image previews and Mermaid diagrams.
const components: Components = {
  a: ({ node: _node, href, children, ...props }) => (
    <a
      {...props}
      href={href}
      onClick={(event) => {
        event.preventDefault();
        if (href) void openLink(href);
      }}
    >
      {children}
    </a>
  ),
  // Wide tables scroll inside their frame instead of widening the page.
  table: ({ node: _node, ...props }) => (
    <div className="markdown-table">
      <table {...props} />
    </div>
  ),
};

/** GitHub-flavored markdown: tables, task lists, strikethrough, bare-URL links. */
const REMARK_PLUGINS = [remarkGfm];

/** Markdown rendered like an assistant message. Raw HTML isn't rendered; links open in the browser. */
export function Markdown({ text, className }: { text: string; className?: string }) {
  return (
    <div className={cn("markdown selectable", className)}>
      <ReactMarkdown remarkPlugins={REMARK_PLUGINS} components={components}>
        {text}
      </ReactMarkdown>
    </div>
  );
}
