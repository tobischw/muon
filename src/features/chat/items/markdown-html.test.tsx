import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => new Promise(() => {})) }));
const theme = vi.hoisted(() => ({ dark: true }));
vi.mock("@/hooks/use-prefers-dark", () => ({ usePrefersDark: () => theme.dark }));

const { Markdown } = await import("./Markdown");
const { TranscriptAgentContext } = await import("../transcript-agent");

const render = (text: string) => renderToStaticMarkup(<Markdown text={text} html />);

/** The top of Muon's README, as written. */
const README_HEADER = `<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="docs/images/hero-light.png" />
    <img alt="Muon — Run many agents. Follow every one." src="docs/images/hero-dark.png" width="100%" />
  </picture>
</p>

<p align="center">
  <a href="https://github.com/tobischw/muon/releases/latest"><b>Download for macOS</b></a> &middot; <a href="#tour">Tour</a> &middot; <a href="#features">Features</a>
</p>

<p align="center">
  <sub>Threads and scheduled work in the sidebar.</sub>
</p>

## Tour
`;

describe("raw HTML in markdown", () => {
  it("strips scripts, handlers, styles, iframes and javascript: URLs", () => {
    const html = render(
      [
        `<script>alert(1)</script>`,
        `<img src="https://x.dev/a.png" onerror="alert(1)" style="position:fixed">`,
        `<a href="javascript:alert(1)" onclick="alert(1)">x</a>`,
        `<iframe src="https://evil.dev"></iframe>`,
        `<style>body{display:none}</style>`,
        `<form action="https://evil.dev"><input name="q"></form>`,
        `<picture><source srcset="javascript:alert(1)"><img src="data:image/png;base64,AA" alt="d"></picture>`,
        `<div id="root" onmouseover="x()">ok</div>`,
      ].join("\n\n"),
    );
    expect(html).not.toMatch(/<script|alert|onerror|onclick|onmouseover|style|display|<iframe|<form|javascript:|data:image/);
    // As on GitHub, an `<input>` can only be a task list's disabled checkbox.
    expect(html).toContain('<input disabled="" type="checkbox"');
    expect(html).toContain('<img src="https://x.dev/a.png"');
    expect(html).toContain('id="user-content-root"');
  });

  it("keeps GitHub's layout tags", () => {
    const html = render(`<div align="center"><details open><summary>More</summary><kbd>⌘K</kbd> H<sub>2</sub>O x<sup>2</sup><br></details></div>`);
    for (const tag of ['<div align="center">', "<details open", "<summary>", "<kbd>", "<sub>", "<sup>", "<br/>"]) expect(html).toContain(tag);
  });

  it("is off unless asked for", () => {
    const html = renderToStaticMarkup(<Markdown text={`<p align="center"><b>hi</b></p>`} />);
    expect(html).not.toContain("<b>");
  });

  it("renders the README header as elements, with heading anchors", () => {
    const html = render(README_HEADER);
    expect(html).not.toContain("&lt;");
    expect(html).toContain('<p align="center">');
    expect(html).toMatch(/<img src="docs\/images\/hero-dark.png" alt="Muon — Run many agents. Follow every one." width="100%"/);
    expect(html).toContain('<a href="https://github.com/tobischw/muon/releases/latest"><b>Download for macOS</b></a>');
    expect(html).toContain('<a href="#tour">Tour</a>');
    expect(html).toContain("<sub>Threads and scheduled work in the sidebar.</sub>");
    expect(html).toContain('<h2 id="tour">Tour</h2>');
  });

  it("picks the picture source for the app's theme", () => {
    theme.dark = false;
    try {
      expect(render(README_HEADER)).toContain('src="docs/images/hero-light.png"');
    } finally {
      theme.dark = true;
    }
  });

  it("reads a file's relative images from its worktree, and not from outside it", () => {
    const html = renderToStaticMarkup(
      <TranscriptAgentContext value="agent-1">
        <Markdown text={`![shot](images/a.png) <img src="../../secret.png" alt="escape"> ![remote](https://x.dev/b.png)`} html filePath="docs/guide.md" />
      </TranscriptAgentContext>,
    );
    // Local images wait to scroll into view before they're read.
    expect(html).toContain('role="img" aria-label="shot"');
    expect(html).toContain('<span title="../../secret.png">escape</span>');
    expect(html).toContain('<img src="https://x.dev/b.png"');
  });
});
