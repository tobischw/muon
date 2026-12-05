import { renderToStaticMarkup } from "react-dom/server";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { describe, expect, it, vi } from "vitest";
import { SAMPLE_REPLY } from "../transcript-fixture";

vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => new Promise(() => {})) }));

const { Markdown } = await import("./Markdown");
const { WorktreeFilesContext } = await import("./media/worktree");

/**
 * Tags and text, leaving out attributes, the frames (`div`s: the container, tables' scroll frame)
 * and the newlines a whole parse puts between top-level blocks.
 */
const shape = (html: string) =>
  html
    .replace(/<(\/?\w+)[^>]*>/g, "<$1>")
    .replace(/<\/?div>/g, "")
    .replace(/>\n</g, "><");

describe("Markdown", () => {
  it("renders block by block as it would whole", () => {
    const text = `${SAMPLE_REPLY}\n\n1. one\n\n2. two\n\n> quoted\n\n~~~\na\n\nb\n~~~`;
    const whole = renderToStaticMarkup(
      <div>
        <ReactMarkdown remarkPlugins={[remarkGfm]}>{text}</ReactMarkdown>
      </div>,
    );
    const blocks = renderToStaticMarkup(<Markdown text={text} />);
    expect(shape(blocks)).toBe(shape(whole));
  });

  it("shows images as links when told not to load them", () => {
    const text = "See ![chart](https://evil.dev/x.png?d=secret) and ![](http://localhost:9/y.png).";
    const loaded = renderToStaticMarkup(<Markdown text={text} />);
    expect(loaded).toContain("<img");
    const unloaded = renderToStaticMarkup(<Markdown text={text} loadImages={false} />);
    expect(unloaded).not.toContain("<img");
    expect(unloaded).toContain('href="https://evil.dev/x.png?d=secret"');
    expect(unloaded).toContain(">chart</a>");
    expect(unloaded).toContain(">http://localhost:9/y.png</a>");
  });

  it("links paths to the worktree files its view provides", () => {
    const text = "Changed `src/lib/parse.ts` and src/lib/parse.ts, not `src/lib/gone.ts`.";
    const html = renderToStaticMarkup(
      <WorktreeFilesContext value={new Set(["src/lib/parse.ts"])}>
        <Markdown text={text} />
      </WorktreeFilesContext>,
    );
    expect(html.match(/role="link"/g)).toHaveLength(2);
    expect(renderToStaticMarkup(<Markdown text={text} />)).not.toContain('role="link"');
  });
});
