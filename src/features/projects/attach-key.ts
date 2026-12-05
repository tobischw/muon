/**
 * Where the new-project composer keeps its attached files, wherever it's shown. Not a thread's key:
 * a file chip for a new thread is about another thread's worktree, which a new project can't use.
 */
export const NEW_PROJECT_ATTACH_KEY = "newProject";
