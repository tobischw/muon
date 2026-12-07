// @vitest-environment jsdom
import { cleanup, render } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn(), revealItemInDir: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));

const { MessageText } = await import("./MessageText");

afterEach(cleanup);

const chips = (container: HTMLElement) => [...container.querySelectorAll("span.border")].map((s) => s.textContent);

describe("MessageText", () => {
  it("shows the skills a message started as chips, and leaves paths alone", () => {
    const { container } = render(<MessageText text={"/review the auth module\n/tmp is full"} skills={["review"]} />);
    expect(chips(container)).toEqual(["/review"]);
    expect(container.textContent).toBe("/review the auth module\n/tmp is full");
  });

  it("marks no token after inline code on the same line, or without started skills", () => {
    expect(chips(render(<MessageText text={"`x` /review"} skills={["review"]} />).container)).toEqual([]);
    expect(chips(render(<MessageText text="/review it" />).container)).toEqual([]);
  });
});
