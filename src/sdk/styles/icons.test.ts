// The icon masks in components.css are lucide icons written out as data: URLs (CSS can't
// import them). Check them against the lucide-react the app draws StatusGlyph with.
import { describe, expect, it } from "vitest";
import { readText } from "./read-file";

type IconNode = [string, Record<string, string>][];

const css = readText("./components.css", import.meta.url);

function maskElements(name: string): IconNode {
  const match = css.match(new RegExp(`--m-icon-${name}: url\\("data:image/svg\\+xml,([^"]+)"\\)`));
  if (!match) throw new Error(`no --m-icon-${name} in components.css`);
  const svg = decodeURIComponent(match[1]);
  return [...svg.matchAll(/<(path|circle|line|rect)\s([^>]*?)\/>/g)].map(([, tag, attrs]) => [
    tag,
    Object.fromEntries([...attrs.matchAll(/([\w-]+)='([^']*)'/g)].map(([, key, value]) => [key, value])),
  ]);
}

async function lucide(name: string): Promise<IconNode> {
  const icon = (await import(`lucide-react/icons/${name}`)) as unknown as { __iconData: { node: IconNode } };
  return icon.__iconData.node.map(([tag, { key: _key, ...attrs }]) => [tag, attrs]);
}

describe("icon masks", () => {
  it.each(["check", "x", "circle-slash", "pause"])("%s matches lucide", async (name) => {
    expect(maskElements(name)).toEqual(await lucide(name));
  });
});
