import { describe, expect, it } from "vitest";
import { previewIsWhole, thinkingPreview } from "./thinking-preview";

describe("thinkingPreview", () => {
  it("falls back to Thinking when the text is blank", () => {
    expect(thinkingPreview("", false)).toBe("Thinking");
    expect(thinkingPreview("   \n\n  ", true)).toBe("Thinking");
  });

  it("shows the opening sentence once settled", () => {
    const thought =
      "I'm planning to build a web app, so first I'll check the working directory and load the web-ui skill. I'll keep it efficient but thorough.";
    expect(thinkingPreview(thought, false)).toBe(
      "I'm planning to build a web app, so first I'll check the working directory and load the web-ui skill.",
    );
    expect(thinkingPreview("**Settling the architecture**\n\nA Next.js server will hold the API keys.", false)).toBe("Settling the architecture");
  });

  it("takes another sentence when the first says too little", () => {
    expect(thinkingPreview("\n  First thought\nSecond thought\n", false)).toBe("First thought. Second thought");
    expect(thinkingPreview("Okay. The user wants a music video.", false)).toBe("Okay. The user wants a music video.");
  });

  it("ends on the newest sentence while streaming", () => {
    expect(thinkingPreview("First thought\nSecond thought\n\n  Latest line  \n", true)).toBe("First thought. Second thought. Latest line");
    expect(thinkingPreview("Early on I looked at the parser. Now I'm checking the format support for video", true)).toBe(
      "Now I'm checking the format support for video",
    );
  });

  it("keeps to about a line", () => {
    const long = `${"word ".repeat(60)}end.`;
    const settled = thinkingPreview(long, false);
    expect(settled.endsWith("…")).toBe(true);
    expect(settled.length).toBeLessThanOrEqual(161);
    const live = thinkingPreview(long, true);
    expect(live.startsWith("…")).toBe(true);
    expect(live.endsWith("word end.")).toBe(true);
    expect(live.length).toBeLessThanOrEqual(121);
  });

  it("leaves table rows out", () => {
    expect(thinkingPreview("Checking\n| a | b |\n| --- | --- |\n| 1 | 2 |\nDone", false)).toBe("Checking. Done");
  });

  it("strips markdown markers from settled and live previews", () => {
    expect(thinkingPreview("**Analyzing the request**\n\nLet us read the file.", false)).toBe("Analyzing the request");
    expect(thinkingPreview("### Planning the fix ###\nDetails", false)).toBe("Planning the fix");
    expect(thinkingPreview("**Plan**: check `ThinkingRow.tsx`", false)).toBe("Plan: check ThinkingRow.tsx");
    expect(thinkingPreview("- [x] Inspect [ThinkingRow](https://example.com)", false)).toBe("Inspect ThinkingRow");
    expect(thinkingPreview("1. Review *italic* and ~~old~~ notes", false)).toBe("Review italic and old notes");
    expect(thinkingPreview("> > **Bold with *italic* inside**", false)).toBe("Bold with italic inside");
    expect(thinkingPreview("![diagram](chart.png) overview", false)).toBe("diagram overview");
    expect(thinkingPreview("First line\n**Checking the build", true)).toBe("First line. Checking the build");
  });

  it("keeps math asterisks and underscores inside identifiers", () => {
    expect(thinkingPreview("Compute 2 * 3 * 4 for foo_bar_baz", false)).toBe("Compute 2 * 3 * 4 for foo_bar_baz");
  });

  it("leaves code out: fenced blocks, indented blocks and rules", () => {
    expect(thinkingPreview("\n\n---\n```ts\nconst x = 1;", false)).toBe("Thinking");
    expect(thinkingPreview("Let me write the helper.\n```ts\nconst x = 1;\n```", true)).toBe("Let me write the helper.");
    expect(thinkingPreview("    const x = 1;\nThe helper is short.", false)).toBe("The helper is short.");
    expect(thinkingPreview("   \n---\n  ", false)).toBe("Thinking");
  });

  it("leaves out lines that only echo a command", () => {
    const thought = ["git status --short; git log --oneline -3; git remote -v", "$ pnpm test", "Checking where the repo stands before the scaffold."].join("\n");
    expect(thinkingPreview(thought, false)).toBe("Checking where the repo stands before the scaffold.");
    expect(thinkingPreview("ls -a", true)).toBe("Thinking");
    // A sentence about a command is a thought.
    expect(thinkingPreview("git status shows a clean tree, so the scaffold can go in.", false)).toBe("git status shows a clean tree, so the scaffold can go in.");
  });

  it("drops inline code too long to read at a glance", () => {
    expect(thinkingPreview("I'll run `git status --short && git log --oneline -3` to see where things stand.", false)).toBe(
      "I'll run … to see where things stand.",
    );
    expect(thinkingPreview("The `ls -a` output lists `package.json`.", false)).toBe("The ls -a output lists package.json.");
  });

  it("knows when the line already says it all", () => {
    expect(previewIsWhole("Confirmed the retry path never refreshes the token.")).toBe(true);
    expect(previewIsWhole("Confirmed the bug. Editing auth.py to add the refresh call.")).toBe(false);
    expect(previewIsWhole("**Checking the renderer**")).toBe(false);
    expect(previewIsWhole("")).toBe(false);
  });
});
