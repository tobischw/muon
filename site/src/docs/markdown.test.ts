import { describe, expect, it } from "vitest";
import { descriptionOf, headingsOf, plainText, slugify, statusOf, titleOf } from "./markdown";

describe("slugify", () => {
  it("makes plain anchors", () => {
    expect(slugify("Running a relay")).toBe("running-a-relay");
    expect(slugify("⌘K and shortcuts")).toBe("k-and-shortcuts");
    expect(slugify("Members mode vs. host mode")).toBe("members-mode-vs-host-mode");
    expect(slugify("Behind Caddy (recommended)")).toBe("behind-caddy-recommended");
  });
});

describe("headingsOf", () => {
  it("lists second- and third-level headings, as shown", () => {
    const page = "# Title\n\n## Run `muon-relay`\n\ntext\n\n### With [Caddy](https://caddyserver.com)\n";
    expect(headingsOf(page)).toEqual([
      { id: "run-muon-relay", text: "Run muon-relay", level: 2 },
      { id: "with-caddy", text: "With Caddy", level: 3 },
    ]);
  });

  it("skips headings inside fenced code", () => {
    const page = "## Real\n\n```sh\n## not a heading\n```\n\n~~~\n### nor this\n~~~\n## Also real";
    expect(headingsOf(page).map((h) => h.text)).toEqual(["Real", "Also real"]);
  });
});

describe("plainText and titleOf", () => {
  it("drops inline markup", () => {
    expect(plainText("**Bold** and _em_ and `code`")).toBe("Bold and em and code");
    expect(titleOf("intro\n# Whose keys pay\n## Later")).toBe("Whose keys pay");
  });
});

describe("descriptionOf", () => {
  it("takes the first paragraph as plain text, past the title, images and quotes", () => {
    const page = "# Title\n\n> A note\n\n![Shot](shot:diff)\n\nThe **first** paragraph,\nover [two lines](/docs).\n\nThe second.";
    expect(descriptionOf(page)).toBe("The first paragraph, over two lines.");
    expect(descriptionOf("# Only a title\n\n## And a heading")).toBeUndefined();
  });

  it("cuts a long paragraph after a sentence, or else between words", () => {
    const sentences = `${"A first sentence that runs on for quite a while. ".repeat(2)}And then a third one.`;
    expect(descriptionOf(sentences, 110)).toBe("A first sentence that runs on for quite a while. A first sentence that runs on for quite a while.");
    const run = "One sentence, with clauses, that goes on and on, well past the limit";
    expect(descriptionOf(run, 40)).toBe("One sentence, with clauses, that goes…");
  });
});

describe("statusOf", () => {
  it("knows the roadmap's words only", () => {
    expect(statusOf("Shipped")).toBe("done");
    expect(statusOf(" In progress ")).toBe("working");
    expect(statusOf("Planned")).toBe("idle");
    expect(statusOf("Shipped soon")).toBeUndefined();
  });
});
