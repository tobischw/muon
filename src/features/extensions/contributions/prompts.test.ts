import { describe, expect, it } from "vitest";
import type { CommandContribution } from "@/lib/protocol";
import { fillPrompt, slashCommandOptions } from "./prompts";

const command = (over: Partial<CommandContribution>): CommandContribution => ({
  id: "acme.team.standup",
  extensionId: "acme.team",
  title: "Write my standup",
  category: "Team kit",
  icon: null,
  action: { kind: "prompt", text: "Summarize “{{thread.title}}” for standup.", send: true },
  slash: "standup",
  ...over,
});

describe("prompt commands", () => {
  it("fill in the thread's title", () => {
    expect(fillPrompt("Branch for {{thread.title}}, {{thread.title}}", "Fix login")).toBe("Branch for Fix login, Fix login");
    expect(fillPrompt("For {{thread.title}}", null)).toBe("For ");
  });

  it("go under / with their name, title and extension, filled in", () => {
    expect(slashCommandOptions([command({})], {}, "Fix login")).toEqual([
      { kind: "command", name: "standup", description: "Write my standup", hint: null, source: "Team kit", text: "Summarize “Fix login” for standup." },
    ]);
  });

  it("leave out commands without a / name, that aren't prompts, or whose when doesn't hold", () => {
    const offered = slashCommandOptions(
      [
        command({ slash: undefined }),
        command({ action: { kind: "code", name: "x" } }),
        command({ when: "thread.hasBranch" }),
        command({ slash: "ok", when: "!thread.hasBranch" }),
      ],
      { "thread.hasBranch": false },
      null,
    );
    expect(offered.map((o) => o.name)).toEqual(["ok"]);
  });
});
