import type { editor } from "monaco-editor";
import { monaco } from "./setup";

let nextId = 0;

/**
 * A model for one file in one view. Each gets its own URI (so two views of the same file never
 * collide) while keeping the file's path, which Monaco uses to pick the language.
 */
export function createModel(path: string, value: string): editor.ITextModel {
  const uri = monaco.Uri.from({ scheme: "muon", authority: `m${++nextId}`, path: `/${path}` });
  return monaco.editor.createModel(value, undefined, uri);
}

export function isModelFor(model: editor.ITextModel, path: string): boolean {
  return model.uri.path === `/${path}`;
}

/** Replaces the text only when it changed, so a reload with the same content keeps the view as is. Whether it did. */
export function syncValue(model: editor.ITextModel, value: string): boolean {
  if (model.getValue() === value) return false;
  model.setValue(value);
  return true;
}
