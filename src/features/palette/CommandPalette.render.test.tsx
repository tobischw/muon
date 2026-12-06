// @vitest-environment jsdom
// ⌘K opens without restyling the page behind it, and agents streaming while it's open don't
// re-render it. Both used to make it slow with long transcripts loaded.
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { AgentEvent, Envelope } from "@/lib/protocol";

const renders = vi.hoisted(() => ({ threads: 0 }));

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => new Promise(() => {})) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock("./ThreadsGroup", async (importOriginal) => {
  const { ThreadsGroup } = await importOriginal<typeof import("./ThreadsGroup")>();
  return {
    ThreadsGroup: (props: Parameters<typeof ThreadsGroup>[0]) => {
      renders.threads++;
      return ThreadsGroup(props);
    },
  };
});

const { applyEvent, applyEvents, initialAgentsState } = await import("@/store/agents");
const { useAgents } = await import("@/store/agents-store");
const { useUi } = await import("@/store/ui");
const { useWorkspace } = await import("@/store/workspace");
const { CommandPalette } = await import("./CommandPalette");

let seq = 0;
const envelope = (agentId: string, event: AgentEvent): Envelope => ({ seq: ++seq, agentId, at: seq, event });
const spawn = (id: string, title: string): Envelope =>
  envelope(id, {
    type: "spawned",
    agent: { id, parentId: null, rootId: id, projectId: "p1", kind: "thread", title, color: 0, options: { model: "m", effort: "high", mode: "autoEdit" }, cwd: "/tmp", branch: null, forkedFrom: null, createdAt: 0 },
  });
const apply = (agentId: string, event: AgentEvent) => act(() => useAgents.setState((s) => applyEvent(s, envelope(agentId, event))));

beforeAll(() => {
  // jsdom has no layout engine.
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
  Element.prototype.scrollIntoView ??= () => {};
  window.matchMedia ??= () => ({ matches: false, addEventListener() {}, removeEventListener() {} }) as unknown as MediaQueryList;
});

beforeEach(() => {
  useWorkspace.setState({ projects: [{ id: "p1", name: "muon", path: "/src/muon", isGit: true }] });
  useAgents.setState(
    applyEvents(initialAgentsState, [
      spawn("a", "Parser"),
      spawn("b", "Deploy"),
      envelope("a", { type: "userMessage", turn: 1, text: "Tidy the parser" }),
      envelope("a", { type: "status", status: "working", activity: null }),
    ]),
  );
  renders.threads = 0;
});

afterEach(() => {
  act(() => useUi.getState().setPaletteOpen(false));
  cleanup();
});

describe("CommandPalette", () => {
  it("opens on its input without restyling the page, and keeps focus in", () => {
    render(<CommandPalette />);
    act(() => useUi.getState().setPaletteOpen(true));

    const input = screen.getByPlaceholderText("Search threads and commands");
    expect(document.activeElement).toBe(input);
    expect(screen.getByRole("dialog").getAttribute("aria-modal")).toBe("true");
    expect(document.body.style.pointerEvents).toBe("");

    // Focus moving to the page (WebKit's Tab skips buttons) comes back instead of closing ⌘K.
    const outside = document.body.appendChild(document.createElement("input"));
    act(() => outside.focus());
    expect(useUi.getState().paletteOpen).toBe(true);
    expect(document.activeElement).toBe(input);
    outside.remove();

    fireEvent.keyDown(input, { key: "Escape" });
    expect(useUi.getState().paletteOpen).toBe(false);
  });

  it("re-renders its threads only when what they show changes", () => {
    render(<CommandPalette />);
    act(() => useUi.getState().setPaletteOpen(true));
    expect(screen.getByText("Parser")).toBeTruthy();
    const opened = renders.threads;

    for (const text of ["Looking", " at", " it"]) apply("a", { type: "textDelta", text });
    expect(renders.threads).toBe(opened);

    apply("a", { type: "status", status: "idle", activity: null });
    expect(renders.threads).toBe(opened + 1);
  });
});
