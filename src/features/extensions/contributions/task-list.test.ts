import { describe, expect, it } from "vitest";
import type { CommandContribution, TaskListAction } from "@/lib/protocol";
import { taskListButtons } from "./task-list";

const command = (extensionId: string, id: string): CommandContribution => ({
  id: `${extensionId}.${id}`,
  extensionId,
  title: id,
  category: extensionId,
  icon: null,
  action: { kind: "panel", panel: id },
});
const action = (extensionId: string, id: string, title = id): TaskListAction => ({ extensionId, command: `${extensionId}.${id}`, title, icon: null });

describe("taskListButtons", () => {
  it("shows one button per extension, with the action's title", () => {
    const commands = [command("muon.board", "show"), command("muon.board", "other"), command("acme.notes", "notes")];
    const buttons = taskListButtons([action("muon.board", "show", "Board"), action("muon.board", "other"), action("acme.notes", "notes")], commands);
    expect(buttons.map((b) => [b.command.id, b.title])).toEqual([
      ["muon.board.show", "Board"],
      ["acme.notes.notes", "notes"],
    ]);
  });

  it("skips actions whose command isn't active", () => {
    expect(taskListButtons([action("muon.board", "gone")], [])).toEqual([]);
  });
});
