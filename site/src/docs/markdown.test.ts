import { describe, expect, it } from "vitest";
import { headingsOf, plainText, slugify, statusOf, titleOf } from "./markdown";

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

describe("statusOf", () => {
  it("knows the roadmap's words only", () => {
    expect(statusOf("Shipped")).toBe("done");
    expect(statusOf(" In progress ")).toBe("working");
    expect(statusOf("Planned")).toBe("idle");
    expect(statusOf("Shipped soon")).toBeUndefined();
  });
});
