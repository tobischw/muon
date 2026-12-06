// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));

const { ThinkingRow } = await import("./ThinkingRow");

afterEach(cleanup);

describe("ThinkingRow", () => {
  it("strips markdown from the collapsed preview and renders markdown when expanded", () => {
    const note = [
      "**Checking the renderer**",
      "",
      "1. Read `ThinkingRow.tsx`",
      "2. Replace the `<p>` tag with **Markdown**",
      "",
      "| Check | Status |",
      "| --- | --- |",
      "| Tables | Pass |",
    ].join("\n");

    const { container } = render(<ThinkingRow text={note} />);

    const toggle = screen.getByRole("button", { name: "Checking the renderer. Read ThinkingRow.tsx. Replace the <p> tag with Markdown" });
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expect(container.querySelector(".markdown")).toBeNull();

    fireEvent.click(toggle);

    expect(toggle.getAttribute("aria-expanded")).toBe("true");
    const markdown = container.querySelector(".markdown");
    expect(markdown).not.toBeNull();
    expect(markdown?.querySelector("strong")?.textContent).toBe("Checking the renderer");
    expect(markdown?.querySelectorAll("ol > li")).toHaveLength(2);
    expect(markdown?.querySelector("code")?.textContent).toBe("ThinkingRow.tsx");
    expect(markdown?.querySelector("table")).not.toBeNull();
  });
});
