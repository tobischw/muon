import { createContext } from "react";

/** The markdown file being rendered (a worktree or `artifact:` path); paths it names resolve against its folder. */
export const MarkdownFileContext = createContext<string | null>(null);
