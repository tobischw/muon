// A SKILL.md split into its frontmatter and the instructions under it, for the skill's tab. Pure.

export interface SkillFileParts {
  /** The YAML between the `---` lines, without them; empty when there's none. */
  front: string;
  body: string;
}

export function splitSkillFile(text: string): SkillFileParts {
  const match = /^﻿?---[^\S\n]*\n([\s\S]*?)\n---[^\S\n]*(?:\n|$)/.exec(text);
  if (!match) return { front: "", body: text };
  return { front: match[1], body: text.slice(match[0].length).replace(/^\s*\n/, "") };
}
