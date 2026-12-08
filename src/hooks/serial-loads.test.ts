import { describe, expect, it } from "vitest";
import { serialLoads } from "./serial-loads";
import type { Load } from "./use-load";

/** A load whose runs finish when the test says so. */
function controlledLoad() {
  const runs: { resolve: (value: number) => void; reject: (err: unknown) => void }[] = [];
  const load = () =>
    new Promise<number>((resolve, reject) => {
      runs.push({ resolve, reject });
    });
  return { load, runs };
}

const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("serialLoads", () => {
  it("runs one load at a time, and asks made meanwhile as one more", async () => {
    const { load, runs } = controlledLoad();
    const states: Load<number>[] = [];
    const loads = serialLoads(load, (state) => states.push(state));

    loads.request();
    await settled();
    loads.request();
    loads.request();
    loads.request();
    await settled();
    expect(runs).toHaveLength(1);

    runs[0].resolve(1);
    await settled();
    expect(runs).toHaveLength(2);
    runs[1].resolve(2);
    await settled();
    expect(runs).toHaveLength(2);
    expect(states).toEqual([
      { status: "ready", data: 1 },
      { status: "ready", data: 2 },
    ]);
  });

  it("runs again after a failure, and reports it", async () => {
    const { load, runs } = controlledLoad();
    const states: Load<number>[] = [];
    const loads = serialLoads(load, (state) => states.push(state));
    loads.request();
    await settled();
    runs[0].reject(new Error("gone"));
    await settled();
    expect(states).toEqual([{ status: "error", error: "Error: gone" }]);

    loads.request();
    await settled();
    expect(runs).toHaveLength(2);
  });

  it("drops what's still coming once stopped", async () => {
    const { load, runs } = controlledLoad();
    const states: Load<number>[] = [];
    const loads = serialLoads(load, (state) => states.push(state));
    loads.request();
    await settled();
    loads.request();
    loads.stop();
    runs[0].resolve(1);
    await settled();
    loads.request();
    await settled();
    expect(states).toEqual([]);
    expect(runs).toHaveLength(1);
  });
});
