import { describe, expect, it } from "vitest";
import { hookAction, type HookRun } from "./hook-line";

const run = (overrides: Partial<HookRun>): HookRun => ({ event: "PreToolUse", ok: true, decision: null, rewrote: false, addedContext: false, ...overrides });

describe("hookAction", () => {
  it("says what a decision meant for its event", () => {
    expect(hookAction(run({ decision: "deny" }))).toBe("blocked a tool call");
    expect(hookAction(run({ decision: "allow" }))).toBe("approved a tool call");
    expect(hookAction(run({ event: "Stop", decision: "block" }))).toBe("kept the agent working");
    expect(hookAction(run({ event: "PermissionRequest", decision: "deny" }))).toBe("denied a permission request");
  });

  it("lists every change it made", () => {
    expect(hookAction(run({ rewrote: true, addedContext: true }))).toBe("changed a tool call, added context");
    expect(hookAction(run({ event: "UserPromptSubmit", rewrote: true }))).toBe("rewrote the message");
  });

  it("reports failures, and a guard that blocked anyway", () => {
    expect(hookAction(run({ ok: false }))).toBe("hook failed");
    expect(hookAction(run({ ok: false, decision: "deny" }))).toBe("couldn't run and blocked a tool call");
  });
});
