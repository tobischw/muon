import { memo, useContext, type ComponentProps, type MouseEvent } from "react";
import ReactMarkdown, { type Components, type ExtraProps } from "react-markdown";
import remarkGfm from "remark-gfm";
import { openLink } from "@/features/browser/open";
import { DiffBlock } from "@/features/diffs/DiffBlock";
import { MermaidDiagram } from "@/features/mermaid/MermaidDiagram";
import { citationTitle } from "./citations";
import { anchorIds } from "./heading-slugs";
import { markdownBlocks } from "./markdown-blocks";
import { HTML_REHYPE_PLUGINS, HTML_REMARK_REHYPE_OPTIONS } from "./markdown-html";
import { isImagePath, resolveFileRef, splitFileRefs } from "./media/file-refs";
import { FileLink } from "./media/FileLink";
import { ImageStrip } from "./media/ImageStrip";
import { LinkedChildren } from "./media/LinkedChildren";
import { MarkdownFileContext } from "./media/markdown-file";
import { MarkdownImage, Picture } from "./media/MarkdownImage";
import { openFileRef } from "./media/open-file-ref";
import { resolveRelative } from "./media/relative-path";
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

/**
 * Links open in a browser tab (⌘-click: the system browser); a citation is a small number linking to
 * the page it cites. In a markdown file, `#anchor` scrolls to its heading and a relative path opens the file.
 */
function Link({ href, title, children }: ComponentProps<"a">) {
  const file = useContext(MarkdownFileContext);
  const agentId = useWorktreeAgent();
  const open = (e: MouseEvent<HTMLElement>) => {
    e.preventDefault();
    if (!href) return;
    if (href.startsWith("#")) return scrollToAnchor(e.currentTarget, href);
    const path = file === null ? null : resolveRelative(file, href);
    if (path) openFileRef(agentId, { path });
    else openLink(href, { metaKey: e.metaKey });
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

/** Scrolls the markdown around `from` to the element an in-page link names, if it has one. */
function scrollToAnchor(from: HTMLElement, hash: string) {
  const root = from.closest(".markdown");
  const target = anchorIds(hash)
    .map((id) => root?.querySelector(`#${CSS.escape(id)}`))
    .find(Boolean);
  target?.scrollIntoView({ block: "start", behavior: "smooth" });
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
  img: MarkdownImage,
  picture: ({ node }) => <Picture node={node} Image={MarkdownImage} />,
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
const unloadedImages: Components = {
  ...components,
  img: ({ node: _node, ...props }) => <ImageLink {...props} />,
  picture: ({ node }) => <Picture node={node} Image={ImageLink} />,
};

/** GitHub-flavored markdown: tables, task lists, strikethrough, bare-URL links. */
const REMARK_PLUGINS = [remarkGfm];

interface MarkdownProps {
  text: string;
  /** False for text from outside Muon: images become links. */
  loadImages?: boolean;
  /**
   * Render raw HTML, sanitized as on GitHub, and give headings anchors: for documents like a
   * README. Off for model output, so a transcript shows what the model wrote.
   */
  html?: boolean;
  /** The markdown file this is (worktree or `artifact:` path): relative images and links resolve against its folder. */
  filePath?: string;
}

/**
 * Parsing is the costly part of a transcript render, so unchanged text is never parsed again: the
 * whole is memoized on its text, and each top-level block on its own, so text being streamed
 * re-parses only its last block. Blocks render without wrappers: the DOM is as if parsed whole.
 * HTML parses whole, since a tag can open in one block and close in another.
 */
export const Markdown = memo(function Markdown({ text, loadImages = true, html = false, filePath }: MarkdownProps) {
  return (
    <MarkdownFileContext value={filePath ?? null}>
      <div className="markdown selectable">
        {html ? (
          <ReactMarkdown
            remarkPlugins={REMARK_PLUGINS}
            rehypePlugins={HTML_REHYPE_PLUGINS}
            remarkRehypeOptions={HTML_REMARK_REHYPE_OPTIONS}
            components={loadImages ? components : unloadedImages}
          >
            {text}
          </ReactMarkdown>
        ) : (
          markdownBlocks(text).map((block, i) => <MarkdownBlock key={i} text={block} loadImages={loadImages} />)
        )}
      </div>
    </MarkdownFileContext>
  );
});

const MarkdownBlock = memo(function MarkdownBlock({ text, loadImages }: { text: string; loadImages: boolean }) {
  return (
    <ReactMarkdown remarkPlugins={REMARK_PLUGINS} components={loadImages ? components : unloadedImages}>
      {text}
    </ReactMarkdown>
  );
});
