/**
 * The folder name the engine derives from a prompt: its first few words, lowercased and hyphenated.
 * @-mentions say who the prompt is for, not what the project is, so they're left out.
 */
export function folderNameFrom(prompt: string): string {
  return prompt
    .replace(/(^|\s)@\S*/g, " ")
    .split(/[^a-z0-9]+/i)
    .filter(Boolean)
    .slice(0, 5)
    .join("-")
    .toLowerCase();
}
