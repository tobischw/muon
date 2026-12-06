import { Check, Copy, Link as LinkIcon } from "lucide-react";
import { Children, isValidElement, useRef, useState, type ReactNode } from "react";
import Markdown, { defaultUrlTransform, type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { linkClick } from "@site/router";
import { shotFor } from "./content";
import { slugify, statusOf, type Status } from "./markdown";

/** A docs page's markdown, with anchored headings, copyable code, notes and themed screenshots. */
export function DocsMarkdown({ markdown }: { markdown: string }) {
  return (
    <div className="docs-prose">
      <Markdown remarkPlugins={[remarkGfm]} components={COMPONENTS} urlTransform={keepShots}>
        {markdown}
      </Markdown>
    </div>
  );
}

/** react-markdown drops URL schemes it doesn't know; `shot:` names one of the app's screenshots. */
function keepShots(url: string): string {
  return url.startsWith("shot:") ? url : defaultUrlTransform(url);
}

const COMPONENTS: Components = {
  // A screenshot on its own line is a figure, which can't sit inside a paragraph.
  p: ({ node, children }) => {
    const only = node?.children.length === 1 ? node.children[0] : undefined;
    return only?.type === "element" && only.tagName === "img" ? <>{children}</> : <p>{children}</p>;
  },
  h2: ({ children }) => <Heading level={2}>{children}</Heading>,
  h3: ({ children }) => <Heading level={3}>{children}</Heading>,
  a: ({ href, children }) => {
    const external = !!href && /^https?:/.test(href);
    return (
      <a href={href} onClick={linkClick(href)} {...(external ? { target: "_blank", rel: "noreferrer" } : {})}>
        {children}
      </a>
    );
  },
  pre: ({ children }) => <CodeBlock>{children}</CodeBlock>,
  table: ({ children }) => (
    <div className="docs-table">
      <table>{children}</table>
    </div>
  ),
  td: ({ children, style }) => {
    const status = typeof children === "string" ? statusOf(children) : undefined;
    return <td style={style}>{status ? <StatusLabel status={status}>{children}</StatusLabel> : children}</td>;
  },
  blockquote: ({ children }) => <aside className="docs-note">{children}</aside>,
  img: ({ src, alt, title }) => <Screenshot src={typeof src === "string" ? src : undefined} alt={alt ?? ""} caption={title} />,
};

function Heading({ level, children }: { level: 2 | 3; children: ReactNode }) {
  const id = slugify(textOf(children));
  const Tag = level === 2 ? "h2" : "h3";
  return (
    <Tag id={id} className="group">
      {children}
      <a href={`#${id}`} aria-label="Link to this section" className="docs-anchor">
        <LinkIcon className="size-4" strokeWidth={2} />
      </a>
    </Tag>
  );
}

/** The text a heading shows, for its anchor; matches `headingsOf` for "On this page". */
function textOf(node: ReactNode): string {
  return Children.toArray(node)
    .map((child) => {
      if (typeof child === "string" || typeof child === "number") return String(child);
      if (isValidElement<{ children?: ReactNode }>(child)) return textOf(child.props.children);
      return "";
    })
    .join("");
}

function CodeBlock({ children }: { children: ReactNode }) {
  const ref = useRef<HTMLPreElement>(null);
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    const text = ref.current?.innerText.replace(/\n$/, "");
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      // No clipboard (an insecure origin): the text can still be selected.
    }
  };
  return (
    <div className="docs-code group">
      <pre ref={ref}>{children}</pre>
      <button type="button" onClick={copy} aria-label={copied ? "Copied" : "Copy"} className="docs-copy">
        {copied ? <Check className="size-3.5" strokeWidth={2.25} /> : <Copy className="size-3.5" strokeWidth={2} />}
      </button>
    </div>
  );
}

const STATUS_DOT: Record<Status, string> = {
  done: "bg-status-done",
  working: "bg-status-working",
  idle: "bg-status-idle",
};

function StatusLabel({ status, children }: { status: Status; children: ReactNode }) {
  return (
    <span className="inline-flex items-center gap-2 align-top whitespace-nowrap">
      <span className={`size-2 rounded-full ${STATUS_DOT[status]}`} aria-hidden />
      {children}
    </span>
  );
}

/** `![alt](shot:name "caption")`: the app's screenshot in the page's theme. */
function Screenshot({ src, alt, caption }: { src?: string; alt: string; caption?: string }) {
  const shot = shotFor(src);
  if (!shot) return <img src={src} alt={alt} loading="lazy" />;
  return (
    <figure className="docs-shot">
      <img src={shot.light} alt={alt} loading="lazy" className="dark:hidden" />
      <img src={shot.dark} alt={alt} loading="lazy" className="hidden dark:block" />
      {caption && <figcaption>{caption}</figcaption>}
    </figure>
  );
}
