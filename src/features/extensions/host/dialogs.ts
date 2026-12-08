// Dialogs extensions ask Muon to show (`muon.ui.pick`, `confirm`, `input`). Muon draws them and
// names the extension, so a dialog can't pass as Muon's own. One waits at a time per extension;
// others queue behind different extensions' dialogs.
import { create } from "zustand";
import type { PickItem } from "@/lib/extension-host-api";
import { HostCallError } from "./bridge";

export type DialogRequest =
  | { kind: "pick"; title: string; items: PickItem[]; placeholder?: string }
  | { kind: "confirm"; title: string; message?: string; confirmLabel?: string }
  | { kind: "input"; title: string; message?: string; value?: string; placeholder?: string };

/** What each kind resolves to: the picked value, whether confirmed, the text typed. */
export type DialogAnswer = string | boolean | null;

export interface OpenDialog {
  id: number;
  extensionId: string;
  /** The extension's display name, shown above the title. */
  from: string;
  request: DialogRequest;
  answer: (value: DialogAnswer) => void;
}

export const useHostDialogs = create<{ queue: OpenDialog[] }>(() => ({ queue: [] }));

let nextId = 1;

/** Queues the dialog and resolves with the user's answer; refused while the extension has one open. */
export function askUser(extensionId: string, from: string, request: DialogRequest): Promise<DialogAnswer> {
  if (useHostDialogs.getState().queue.some((d) => d.extensionId === extensionId)) {
    return Promise.reject(new HostCallError("invalid", "This extension already has a dialog open"));
  }
  return new Promise((resolve) => {
    const id = nextId++;
    const answer = (value: DialogAnswer) => {
      useHostDialogs.setState((s) => ({ queue: s.queue.filter((d) => d.id !== id) }));
      resolve(value);
    };
    useHostDialogs.setState((s) => ({ queue: [...s.queue, { id, extensionId, from, request, answer }] }));
  });
}

/** What a dismissed dialog answers. */
export function cancelled(request: DialogRequest): DialogAnswer {
  return request.kind === "confirm" ? false : null;
}

/** The value a picked row resolves to. */
export function pickValue(item: PickItem): string {
  return item.value ?? item.label;
}
