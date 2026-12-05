// The project's default model: which model new threads in a project start with.
import { findModel, isModel } from "@/features/providers/model";
import type { AgentOptions, ModelInfo, Project } from "@/lib/protocol";

/** Whether two stored ids name the same model (one may be bare, the other qualified). */
function sameModel(models: ModelInfo[], a: string, b: string): boolean {
  if (a === b) return true;
  const model = findModel(models, a);
  return model !== undefined && isModel(model, b);
}

/** The project's own model while its provider can be used, else `globalModel`. Mirrors the engine's `project_options`. */
export function projectModel(project: Project | undefined, globalModel: string, models: ModelInfo[]): string {
  const own = project?.defaultModel;
  return own && findModel(models, own)?.available ? own : globalModel;
}

/** Options for a new thread in `project`: the global defaults with the project's model. */
export function newThreadOptions(defaults: AgentOptions, project: Project | undefined, models: ModelInfo[]): AgentOptions {
  return { ...defaults, model: projectModel(project, defaults.model, models) };
}

/** Whether to offer `next` as the project's default: the thread's model changed, and new threads don't use `next` already. */
export function offersProjectModel(previous: string, next: string, projectDefault: string, models: ModelInfo[]): boolean {
  return !sameModel(models, previous, next) && !sameModel(models, next, projectDefault);
}
