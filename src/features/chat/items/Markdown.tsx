import { memo, type ComponentProps, type MouseEvent } from "react";
import ReactMarkdown, { type Components, type ExtraProps } from "react-markdown";
import remarkGfm from "remark-gfm";
import { openLink } from "@/features/browser/open";
import { DiffBlock } from "@/features/diffs/DiffBlock";
import { MermaidDiagram } from "@/features/mermaid/MermaidDiagram";
import { citationTitle } from "./citations";
import { markdownBlocks } from "./markdown-blocks";
import { isImagePath, resolveFileRef, splitFileRefs } from "./media/file-refs";
import { FileLink } from "./media/FileLink";
import { ImageStrip } from "./media/ImageStrip";
import { LinkedChildren } from "./media/LinkedChildren";
import { useWorktreeAgent, useWorktreeFiles } from "./media/worktree";

type HastElement = NonNullable<ExtraProps["node"]>;

/** A paragraph with linked file paths, followed by previews of the images it names. */
function Paragraph({ node, children, ...props }: ComponentProps<"p"> & ExtraProps) {
  const agentId = useWorktreeAgent();
  const files = useWorktreeFiles();
  const images = node
    ? [...new Set(splitFileRefs(textOf(node), files).flatMap(({ ref }) => (ref && isImagePath(ref.path) ? [ref.path] : [])))]
    : [];

  return (
    <>
      <p {...props}><LinkedChildren>{children}</LinkedChildren></p>
      {agentId && images.length > 0 && <ImageStrip agentId={agentId} paths={images} />}
    </>
  );
}

/** Inline code that is exactly a file path or artifact (optionally with a line) links to it. */
function Code({ node: _node, children, ...props }: ComponentProps<"code"> & ExtraProps) {
  const files = useWorktreeFiles();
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

/** Links open in a browser tab (⌘-click: the system browser); a citation is a small number linking to the page it cites. */
function Link({ href, title, children }: ComponentProps<"a">) {
  const open = (e: MouseEvent) => {
    e.preventDefault();
    if (href) openLink(href, { metaKey: e.metaKey });
  };
  const cited = citationTitle(title);
  if (cited !== null) {
    return (
      <sup className="ml-0.5">
        <a href={href} title={cited || href} onClick={open} className="text-muted-foreground no-underline hover:text-foreground">
          {children}
        </a>
      </sup>
    );
  }
  return (
    <a href={href} title={title} onClick={open}>
      {children}
    </a>
  );
}

/** An image that isn't loaded: a link to it, by its alt text, that opens in the browser. */
function ImageLink({ src, alt, title }: ComponentProps<"img">) {
  const href = typeof src === "string" ? src : undefined;
  return (
    <Link href={href} title={title ?? href}>
      {alt || href}
    </Link>
  );
}

const components: Components = {
  a: ({ node: _node, ...props }) => <Link {...props} />,
  p: Paragraph,
  code: Code,
  pre: Pre,
  li: ({ node: _node, children, ...props }) => <li {...props}><LinkedChildren>{children}</LinkedChildren></li>,
  em: ({ node: _node, children, ...props }) => <em {...props}><LinkedChildren>{children}</LinkedChildren></em>,
  strong: ({ node: _node, children, ...props }) => <strong {...props}><LinkedChildren>{children}</LinkedChildren></strong>,
  // Wide tables scroll inside their frame instead of widening the transcript.
  table: ({ node: _node, ...props }) => (
    <div className="markdown-table">
      <table {...props} />
    </div>
  ),
  td: ({ node: _node, children, ...props }) => <td {...props}><LinkedChildren>{children}</LinkedChildren></td>,
  th: ({ node: _node, children, ...props }) => <th {...props}><LinkedChildren>{children}</LinkedChildren></th>,
};

/** For text from outside Muon: images become links, so reading it never fetches a URL it names. */
const unloadedImages: Components = { ...components, img: ({ node: _node, ...props }) => <ImageLink {...props} /> };

/** GitHub-flavored markdown: tables, task lists, strikethrough, bare-URL links. */
const REMARK_PLUGINS = [remarkGfm];

/**
 * Parsing is the costly part of a transcript render, so unchanged text is never parsed again: the
 * whole is memoized on its text, and each top-level block on its own, so text being streamed
 * re-parses only its last block. Blocks render without wrappers: the DOM is as if parsed whole.
 */
export const Markdown = memo(function Markdown({ text, loadImages = true }: { text: string; loadImages?: boolean }) {
  return (
    <div className="markdown selectable">
      {markdownBlocks(text).map((block, i) => (
        <MarkdownBlock key={i} text={block} loadImages={loadImages} />
      ))}
    </div>
  );
});

const MarkdownBlock = memo(function MarkdownBlock({ text, loadImages }: { text: string; loadImages: boolean }) {
  return (
    <ReactMarkdown remarkPlugins={REMARK_PLUGINS} components={loadImages ? components : unloadedImages}>
      {text}
    </ReactMarkdown>
  );
});
