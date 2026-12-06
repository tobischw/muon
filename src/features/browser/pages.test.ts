import { describe, expect, it } from "vitest";
import { applyPageEvent, BLANK_PAGE } from "./pages";

describe("applyPageEvent", () => {
  it("follows a load from start to finish", () => {
    let page = applyPageEvent(BLANK_PAGE, { id: "a", url: "https://example.com/", loading: true });
    expect(page).toMatchObject({ url: "https://example.com/", loading: true, title: null });
    page = applyPageEvent(page, { id: "a", title: "Example" });
    page = applyPageEvent(page, { id: "a", url: "https://example.com/", loading: false });
    page = applyPageEvent(page, { id: "a", favicon: "https://example.com/favicon.ico", canGoBack: false, canGoForward: false });
    expect(page).toEqual({
      url: "https://example.com/",
      title: "Example",
      loading: false,
      favicon: "https://example.com/favicon.ico",
      canGoBack: false,
      canGoForward: false,
      error: null,
    });
  });

  it("drops the old title and icon when another address loads", () => {
    const shown = { ...BLANK_PAGE, url: "https://a.example/", title: "A", favicon: "https://a.example/i.png" };
    const next = applyPageEvent(shown, { id: "a", url: "https://b.example/", loading: true });
    expect(next.title).toBeNull();
    expect(next.favicon).toBeNull();
    // A reload of the same address keeps them until the page says otherwise.
    const reload = applyPageEvent(shown, { id: "a", url: "https://a.example/", loading: true });
    expect(reload.title).toBe("A");
  });

  it("clears an error once a page loads", () => {
    const failed = { ...BLANK_PAGE, error: "nope" };
    expect(applyPageEvent(failed, { id: "a", title: "x" }).error).toBe("nope");
    expect(applyPageEvent(failed, { id: "a", url: "https://example.com/", loading: true }).error).toBeNull();
  });
});
