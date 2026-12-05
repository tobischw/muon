/** Markup text written inside an element: leading and trailing blank lines dropped and the
    shared indentation removed, so `<muon-markdown>` and `<muon-code>` can be indented in HTML. */
export function dedent(text: string): string {
  const lines = text.replace(/\r\n?/g, "\n").split("\n");
  while (lines.length > 0 && lines[0].trim() === "") lines.shift();
  while (lines.length > 0 && lines[lines.length - 1].trim() === "") lines.pop();
  const indents = lines.filter((line) => line.trim() !== "").map((line) => line.match(/^[ \t]*/)![0].length);
  const indent = indents.length > 0 ? Math.min(...indents) : 0;
  return lines.map((line) => line.slice(indent)).join("\n");
}
