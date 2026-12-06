import { describe, expect, it } from "vitest";
import type { ProcessInfo } from "@/lib/protocol";
import { dockPorts, dockSummary } from "./dock";

const proc = (command: string, ports: number[] = []) =>
  ({ id: command, command, background: true, startedAt: 0, status: { state: "running" }, ports }) as ProcessInfo;

describe("dockSummary", () => {
  it("names a lone process by its command, without a leading cd", () => {
    expect(dockSummary([proc("cd web && pnpm dev")])).toEqual({ kind: "one", command: "pnpm dev" });
  });

  it("counts several and names the first few", () => {
    expect(dockSummary([proc("pnpm dev"), proc("cargo watch -x test")])).toEqual({
      kind: "many",
      count: "2 processes running",
      commands: "pnpm dev, cargo watch -x test",
    });
    const four = ["pnpm dev", "cargo watch", "tsc -w", "pnpm storybook"].map((c) => proc(c));
    expect(dockSummary(four)).toEqual({ kind: "many", count: "4 processes running", commands: "pnpm dev, cargo watch, tsc -w, …" });
  });

  it("names the user's terminal as theirs", () => {
    const terminal = { ...proc("/bin/zsh"), terminal: true };
    expect(dockSummary([terminal])).toEqual({ kind: "one", command: "Your terminal" });
    expect(dockSummary([proc("pnpm dev"), { ...terminal, foreground: "vim" }])).toMatchObject({ commands: "pnpm dev, vim" });
  });

  it("shortens long commands in the list", () => {
    const summary = dockSummary([proc("pnpm exec vite --host 0.0.0.0 --port 5173"), proc("pnpm test")]);
    expect(summary.kind === "many" && summary.commands).toBe("pnpm exec vite --host 0…, pnpm test");
  });
});

describe("dockPorts", () => {
  it("lists each announced port once, in order", () => {
    expect(dockPorts([proc("a", [5173]), proc("b"), proc("c", [8080, 5173])])).toEqual([5173, 8080]);
  });
});
