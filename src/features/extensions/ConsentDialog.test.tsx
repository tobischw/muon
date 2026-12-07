// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { InstallPlan } from "@/lib/protocol";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));

const { ConsentDialog } = await import("./ConsentDialog");
const { installExtension, useConsent } = await import("./install");

const UPDATE_PLAN: InstallPlan = {
  planId: "plan-1",
  id: "muon-samples.guardrails",
  displayName: "Guardrails",
  publisher: { id: "muon-samples", displayName: "Muon Samples", verified: false },
  version: "1.1.0",
  size: 20_480,
  source: { kind: "marketplace", sourceId: "muon", url: "https://market.muon.dev", sha256: "abc" },
  capabilities: [
    { id: "hooks:PreToolUse", group: "agents", text: "Runs before every bash command and can block it", detail: "bash" },
    { id: "shell:hooks.PreToolUse", group: "code", text: "Runs a script before tool calls", detail: "node guard.mjs" },
    { id: "network:https://rules.acme.dev", group: "data", text: "Connects to rules.acme.dev", detail: null },
    { id: "settings", group: "low", text: "Adds settings", detail: null },
  ],
  newPermissions: ["network:https://rules.acme.dev"],
  replaces: "1.0.0",
};

beforeEach(() => {
  invoke.mockReset();
  useConsent.setState({ queue: [] });
});
afterEach(cleanup);

describe("ConsentDialog", () => {
  it("lists every capability by risk and marks the ones an update adds", async () => {
    render(<ConsentDialog />);
    act(() => useConsent.setState({ queue: [{ plan: UPDATE_PLAN, publisher: "Muon Samples", answer: () => {} }] }));

    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Update Guardrails?")).toBeTruthy();
    expect(within(dialog).getByText(/Install it only if you trust Muon Samples/)).toBeTruthy();
    expect(within(dialog).getByText("1 new capability since 1.0.0.")).toBeTruthy();

    const groups = within(dialog).getAllByRole("region").map((section) => section.getAttribute("aria-label"));
    expect(groups).toEqual(["Can change what agents do", "Can run code on your computer", "Can read or send your data", "Low risk"]);

    const added = within(dialog).getByRole("region", { name: "Can read or send your data" });
    expect(within(added).getByText("New")).toBeTruthy();
    expect(within(dialog).getAllByText("New")).toHaveLength(1);
    expect(within(dialog).getByText("node guard.mjs")).toBeTruthy();
  });

  it("says when a skill pack's skills bring scripts the agent can run", async () => {
    const plan: InstallPlan = {
      ...UPDATE_PLAN,
      id: "muon-samples.release-kit",
      displayName: "Release kit",
      version: "1.0.0",
      replaces: null,
      newPermissions: [],
      capabilities: [
        { id: "skills", group: "agents", text: "Adds skills that change what agents are told; agents may act on them", detail: null },
        { id: "skills:scripts#0a1b2c3d4e5f", group: "code", text: "Includes scripts the agent can run", detail: "bump-version\nchangelog-entry" },
      ],
    };
    render(<ConsentDialog />);
    act(() => useConsent.setState({ queue: [{ plan, publisher: "Muon Samples", answer: () => {} }] }));

    const dialog = await screen.findByRole("dialog");
    const code = within(dialog).getByRole("region", { name: "Can run code on your computer" });
    expect(within(code).getByText("Includes scripts the agent can run")).toBeTruthy();
    expect(within(code).getByText(/bump-version/)).toBeTruthy();
  });

  it("installs only after the user agrees", async () => {
    invoke.mockImplementation(async (command: string) => {
      if (command === "extension_plan_install") return UPDATE_PLAN;
      if (command === "extension_install") return { id: UPDATE_PLAN.id, displayName: "Guardrails" };
      if (command === "extensions") return { generation: 2, safeMode: false, extensions: [], recommended: [] };
      if (command === "extension_contributions") return null;
      throw new Error(`unexpected ${command}`);
    });
    render(<ConsentDialog />);

    let installed: Promise<boolean> = Promise.resolve(false);
    act(() => {
      installed = installExtension({ kind: "marketplace", id: UPDATE_PLAN.id, source: null, version: null }, "Muon Samples");
    });
    const dialog = await screen.findByRole("dialog");
    expect(invoke).not.toHaveBeenCalledWith("extension_install", expect.anything());

    fireEvent.click(within(dialog).getByRole("button", { name: "Update" }));
    expect(await installed).toBe(true);
    expect(invoke).toHaveBeenCalledWith("extension_install", { planId: "plan-1" });
  });

  it("installs nothing when cancelled", async () => {
    invoke.mockResolvedValueOnce(UPDATE_PLAN);
    render(<ConsentDialog />);
    let installed: Promise<boolean> = Promise.resolve(true);
    act(() => {
      installed = installExtension({ kind: "marketplace", id: UPDATE_PLAN.id, source: null, version: null });
    });
    fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Cancel" }));
    expect(await installed).toBe(false);
    expect(invoke).toHaveBeenCalledTimes(1);
  });
});
