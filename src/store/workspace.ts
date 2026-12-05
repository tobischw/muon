// Projects, settings and the model list: data loaded from the engine.
import { create } from "zustand";
import { api } from "@/lib/api";
import type { AgentOptions, AttachmentUpload, ModelInfo, NewProject, Project, ProjectId, Settings } from "@/lib/protocol";
import { useTabs } from "@/features/workspace/tabs-store";

interface WorkspaceStore {
  projects: Project[];
  settings: Settings | null;
  models: ModelInfo[];
  load: () => Promise<void>;
  /** Registers a folder and opens it as a project tab. */
  addProject: (path: string) => Promise<void>;
  /** Creates a project folder from a prompt and starts its first thread; refreshes the project list. */
  createProject: (
    prompt: string,
    options: AgentOptions,
    name: string | null,
    shareWith?: string[],
    attachments?: AttachmentUpload[],
  ) => Promise<NewProject>;
  /** Refetches the model list and settings (model availability and `hasApiKey` follow provider keys). */
  refreshModels: () => Promise<void>;
  setDefaults: (defaults: AgentOptions) => Promise<void>;
  /** Sets the model for new threads in a project; `null` goes back to the global default. */
  setProjectModel: (projectId: ProjectId, model: string | null) => Promise<void>;
}

export const useWorkspace = create<WorkspaceStore>((set, get) => ({
  projects: [],
  settings: null,
  models: [],

  load: async () => {
    const [projects, settings, models] = await Promise.all([api.listProjects(), api.settings(), api.models()]);
    set({ projects, settings, models });
    useTabs.getState().reconcile(projects.map((p) => p.id));
  },

  addProject: async (path) => {
    const project = await api.addProject(path);
    set({ projects: [...get().projects.filter((p) => p.id !== project.id), project] });
    useTabs.getState().openProject(project.id);
  },

  createProject: async (prompt, options, name, shareWith, attachments) => {
    const created = await api.createProject(prompt, options, name, shareWith, attachments);
    set({ projects: await api.listProjects() });
    return created;
  },

  refreshModels: async () => {
    const [settings, models] = await Promise.all([api.settings(), api.models()]);
    set({ settings, models });
  },

  setDefaults: async (defaults) => {
    await api.setDefaults(defaults);
    set({ settings: await api.settings() });
  },

  setProjectModel: async (projectId, model) => {
    const project = await api.setProjectModel(projectId, model);
    set({ projects: get().projects.map((p) => (p.id === project.id ? project : p)) });
  },
}));
