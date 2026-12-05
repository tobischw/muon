import { describe, expect, it } from "vitest";
import type { CommandContribution, ComposerAction } from "@/lib/protocol";
import { composerButtons } from "./composer";

const command = (extensionId: string, id: string): CommandContribution => ({
  id: `${extensionId}.${id}`,
  extensionId,
  title: id,
  category: extensionId,
  icon: null,
  action: { kind: "prompt", text: id, send: true },
});
const action = (extensionId: string, id: string): ComposerAction => ({ extensionId, command: `${extensionId}.${id}`, icon: null });

describe("composerButtons", () => {
  it("shows two buttons per extension and overflows the rest", () => {
    const commands = ["a", "b", "c"].map((id) => command("acme.pr", id)).concat(command("acme.notes", "save"));
    const actions = [action("acme.pr", "a"), action("acme.pr", "b"), action("acme.pr", "c"), action("acme.notes", "save")];
    const { shown, overflow } = composerButtons(actions, commands);
    expect(shown.map((b) => b.command.id)).toEqual(["acme.pr.a", "acme.pr.b", "acme.notes.save"]);
    expect(overflow.map((b) => b.command.id)).toEqual(["acme.pr.c"]);
  });

  it("skips actions whose command doesn't exist", () => {
    expect(composerButtons([action("acme.pr", "gone")], []).shown).toEqual([]);
  });
});
