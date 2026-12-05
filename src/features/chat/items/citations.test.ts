import { describe, expect, it } from "vitest";
import { citationTitle, citedMarkdown } from "./citations";

const blog = { url: "https://blog.rust-lang.org/", title: 'The "Rust" Blog' };
const guide = { url: "https://doc.rust-lang.org/a b" };

describe("citedMarkdown", () => {
  it("numbers pages and places each mark where it was cited, before trailing space", () => {
    const text = "Rust 2027 is next.\n\nSee the guide.";
    const marked = citedMarkdown(text, [
      { at: 20, sources: [blog] },
      { at: text.length, sources: [guide, blog] },
    ]);
    expect(marked).toBe(
      'Rust 2027 is next.[1](<https://blog.rust-lang.org/> "muon-cite:The Rust Blog")\n\n' +
        'See the guide.[2](<https://doc.rust-lang.org/a%20b> "muon-cite:")[1](<https://blog.rust-lang.org/> "muon-cite:The Rust Blog")',
    );
  });

  it("leaves text without citations alone, and skips marks past a shortened text", () => {
    expect(citedMarkdown("Plain.", undefined)).toBe("Plain.");
    expect(citedMarkdown("Cut", [{ at: 10, sources: [blog] }])).toBe("Cut");
  });

  it("tells citation links from others", () => {
    expect(citationTitle("muon-cite:Rust Blog")).toBe("Rust Blog");
    expect(citationTitle("muon-cite:")).toBe("");
    expect(citationTitle("A link")).toBeNull();
    expect(citationTitle(undefined)).toBeNull();
  });
});
