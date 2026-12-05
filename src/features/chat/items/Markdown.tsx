import type { ComponentProps } from "react";
import ReactMarkdown, { type Components, type ExtraProps } from "react-markdown";
import { openUrl } from "@tauri-apps/plugin-opener";
import remarkGfm from "remark-gfm";
import { DiffBlock } from "@/features/diffs/DiffBlock";
import { MermaidDiagram } from "@/features/mermaid/MermaidDiagram";
import { NO_FILES, isImagePath, resolveFileRef, splitFileRefs } from "./media/file-refs";
import { FileLink } from "./media/FileLink";
import { ImageStrip } from "./media/ImageStrip";
import { linkChildren } from "./media/link-children";
import { useFileIndex, useWorktreeAgent } from "./media/worktree";

type HastElement = NonNullable<ExtraProps["node"]>;

/** A paragraph with linked file paths, followed by previews of the images it names. */
function Paragraph({ node, children, ...props }: ComponentProps<"p"> & ExtraProps) {
  const agentId = useWorktreeAgent();
  const files = useFileIndex(agentId) ?? NO_FILES;
  const images = node
    ? [...new Set(splitFileRefs(textOf(node), files).flatMap(({ ref }) => (ref && isImagePath(ref.path) ? [ref.path] : [])))]
    : [];

  return (
    <>
      <p {...props}>{linkChildren(children)}</p>
      {agentId && images.length > 0 && <ImageStrip agentId={agentId} paths={images} />}
    </>
  );
}

/** Inline code that is exactly a file path or artifact (optionally with a line) links to it. */
function Code({ node: _node, children, ...props }: ComponentProps<"code"> & ExtraProps) {
  const files = useFileIndex(useWorktreeAgent()) ?? NO_FILES;
  const code = <code {...props}>{children}</code>;
  // Fenced blocks carry a trailing newline (and usually a language class); leave them be.
  if (props.className || typeof children !== "string" || children.includes("\n")) return code;
  const ref = resolveFileRef(children, files);
  return ref ? <FileLink fileRef={ref}>{code}</FileLink> : code;
}

/** Fenced `mermaid` blocks render as diagrams, `diff` blocks can open in the diff editor; other blocks as code. */
function Pre({ node, children, ...props }: ComponentProps<"pre"> & ExtraProps) {
  const code = node?.children[0];
  const language = code?.type === "element" && code.tagName === "code" ? languageOf(code) : undefined;
  if (code?.type === "element" && language === "mermaid") {
    return <MermaidDiagram code={textOf(code).replace(/\n$/, "")} />;
  }
  if (code?.type === "element" && (language === "diff" || language === "patch")) {
    return (
      <DiffBlock body={textOf(code)} {...props}>
        {children}
      </DiffBlock>
    );
  }
  return <pre {...props}>{children}</pre>;
}

/** A fenced block's language, from its `language-…` class. */
function languageOf(code: HastElement): string | undefined {
  const classes = code.properties.className;
  const names = Array.isArray(classes) ? classes.map(String) : [];
  return names.find((name) => name.startsWith("language-"))?.slice("language-".length);
}

function textOf(node: HastElement): string {
  return node.children
    .map((child) => (child.type === "text" ? child.value : child.type === "element" ? textOf(child) : ""))
    .join("");
}

const components: Components = {
  a: ({ href, children }) => (
    <a
      href={href}
      onClick={(e) => {
        e.preventDefault();
        if (href) void openUrl(href);
      }}
    >
      {children}
    </a>
  ),
  p: Paragraph,
  code: Code,
  pre: Pre,
  li: ({ node: _node, children, ...props }) => <li {...props}>{linkChildren(children)}</li>,
  em: ({ node: _node, children, ...props }) => <em {...props}>{linkChildren(children)}</em>,
  strong: ({ node: _node, children, ...props }) => <strong {...props}>{linkChildren(children)}</strong>,
  // Wide tables scroll inside their frame instead of widening the transcript.
  table: ({ node: _node, ...props }) => (
    <div className="markdown-table">
      <table {...props} />
    </div>
  ),
  td: ({ node: _node, children, ...props }) => <td {...props}>{linkChildren(children)}</td>,
  th: ({ node: _node, children, ...props }) => <th {...props}>{linkChildren(children)}</th>,
};

/** GitHub-flavored markdown: tables, task lists, strikethrough, bare-URL links. */
const REMARK_PLUGINS = [remarkGfm];

export function Markdown({ text }: { text: string }) {
  return (
    <div className="markdown selectable">
      <ReactMarkdown remarkPlugins={REMARK_PLUGINS} components={components}>
        {text}
      </ReactMarkdown>
    </div>
  );
}
