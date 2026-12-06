import { describe, expect, it } from "vitest";
import { frameAt, LOOP_SECONDS, loopSecond, openCardId, STILL_SECONDS, taskProgress, threadsOf, type Frame } from "./timeline";

const statuses = (frame: Frame) => frame.agents.map((a) => [a.id, a.status, a.activity]);

describe("frameAt", () => {
  it("starts with two subagents working in parallel under the selected thread", () => {
    const frame = frameAt(0);
    expect(frame.byId["apple-pay"].childIds).toEqual(["payment-sheet", "checkout-tests"]);
    expect(frame.byId["payment-sheet"].status).toBe("working");
    expect(frame.byId["checkout-tests"].status).toBe("working");
    expect(frame.byId["apple-pay"].activity).toBe("Waiting on Payment sheet +1 more");
  });

  it("finishes a subagent, then spawns a new one", () => {
    const afterDone = frameAt(9.5);
    expect(afterDone.byId["payment-sheet"].status).toBe("done");
    expect(afterDone.byId["payment-sheet"].activity).toBe("Added ApplePayButton and the payment sheet");
    expect(afterDone.byId["merchant-validation"]).toBeUndefined();
    expect(afterDone.byId["apple-pay"].activity).toBe("Waiting on Checkout tests");

    const afterSpawn = frameAt(11.5);
    expect(afterSpawn.byId["apple-pay"].childIds).toContain("merchant-validation");
    expect(afterSpawn.byId["merchant-validation"].activity).toBe("Read server/payments/stripe.ts");
  });

  it("cycles activity lines through tool calls", () => {
    const lines = new Set([0, 4, 8, 12, 16, 20].map((s) => frameAt(s).byId["checkout-tests"].activity));
    expect(lines.size).toBeGreaterThan(3);
  });

  it("ticks tasks off as the loop goes", () => {
    expect(taskProgress(frameAt(0).byId["apple-pay"].tasks)).toBe("1/5");
    expect(taskProgress(frameAt(10).byId["apple-pay"].tasks)).toBe("2/5");
    expect(taskProgress(frameAt(16).byId["checkout-tests"].tasks)).toBe("2/3");
    expect(taskProgress(frameAt(0).byId["payment-sheet"].tasks)).toBeNull();
  });

  it("keeps someone waiting on the user", () => {
    for (let s = 0; s < LOOP_SECONDS; s += 3) {
      expect(frameAt(s).byId["orders-migration"]).toMatchObject({ status: "waiting", activity: "Approve: Run pnpm db:migrate" });
    }
  });

  it("repeats every loop", () => {
    for (const s of [0, 5, 9.5, 13, 23.9]) expect(statuses(frameAt(s + LOOP_SECONDS))).toEqual(statuses(frameAt(s)));
  });

  it("keeps timers of agents that work all loop counting across the restart", () => {
    const before = frameAt(LOOP_SECONDS - 1).byId["checkout-tests"].elapsedMs;
    const after = frameAt(LOOP_SECONDS + 1).byId["checkout-tests"].elapsedMs;
    expect(after - before).toBe(2000);
  });

  it("stops the timer of a finished subagent", () => {
    expect(frameAt(12).byId["payment-sheet"].elapsedMs).toBe(frameAt(20).byId["payment-sheet"].elapsedMs);
  });

  it("lists recent steps without the call still running, carrying history across the loop", () => {
    const tests = frameAt(1).byId["checkout-tests"];
    expect(tests.activity).toBe("Read src/checkout/CheckoutForm.test.tsx");
    expect(tests.recentSteps.map((s) => s.title)).toEqual(["Write e2e/apple-pay.spec.ts", "Run pnpm playwright test apple-pay"]);
  });

  it("lists threads with their children after them", () => {
    const frame = frameAt(STILL_SECONDS);
    expect(threadsOf(frame).map((a) => a.id)).toEqual(["apple-pay", "search", "cart-rounding", "orders-migration"]);
    for (const agent of frame.agents) {
      for (const childId of agent.childIds) expect(frame.byId[childId].depth).toBe(agent.depth + 1);
    }
  });
});

describe("the selected thread's changes and process", () => {
  it("counts files as the subagents write and edit them", () => {
    expect(frameAt(0).changedFiles).toBe(4);
    expect(frameAt(4).changedFiles).toBe(6);
    expect(frameAt(21).changedFiles).toBe(8);
    expect(frameAt(LOOP_SECONDS).changedFiles).toBe(4);
  });

  it("keeps the dev server's runtime counting across the restart", () => {
    const before = frameAt(LOOP_SECONDS - 1).process.runtimeMs;
    expect(frameAt(LOOP_SECONDS + 1).process.runtimeMs - before).toBe(2000);
  });

  it("shows a finished thread as done from the start", () => {
    expect(frameAt(0).byId["cart-rounding"]).toMatchObject({ status: "done", activity: "Rounded each line before summing" });
  });
});

describe("openCardId", () => {
  it("keeps the newest running subagent's card open", () => {
    expect(openCardId(frameAt(0), "apple-pay")).toBe("checkout-tests");
    expect(openCardId(frameAt(10), "apple-pay")).toBe("checkout-tests");
    expect(openCardId(frameAt(STILL_SECONDS), "apple-pay")).toBe("merchant-validation");
  });

  it("opens none without running subagents", () => {
    expect(openCardId(frameAt(0), "search-trigram")).toBeNull();
  });
});

describe("loopSecond", () => {
  it("wraps into the loop", () => {
    expect(loopSecond(LOOP_SECONDS + 2.5)).toBe(2.5);
    expect(loopSecond(0)).toBe(0);
  });
});
