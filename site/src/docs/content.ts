// The docs' markdown and screenshots, bundled at build time.
import { markdownFiles } from "./routes";

const pages = import.meta.glob("./pages/**/*.md", { query: "?raw", import: "default", eager: true }) as Record<string, string>;

/** The markdown of the page at `slug`. */
export function markdownFor(slug: string): string | undefined {
  return markdownFiles(slug)
    .map((file) => pages[`./${file}`])
    .find((markdown) => markdown !== undefined);
}

// The README's screenshots (docs/images), most in a light and a dark version.
const images = import.meta.glob(["../../../docs/images/*.png", "!**/hero-*"], { query: "?url", import: "default", eager: true }) as Record<string, string>;

export interface Shot {
  light: string;
  dark: string;
}

/** `shot:interactive` in a page's markdown: the light and dark screenshot of that name. */
export function shotFor(src: string | undefined): Shot | undefined {
  const name = src?.match(/^shot:([a-z-]+)$/)?.[1];
  if (!name) return undefined;
  const url = (file: string) => images[`../../../docs/images/${file}.png`];
  const light = url(`${name}-light`) ?? url(name);
  const dark = url(`${name}-dark`) ?? url(name);
  return light && dark ? { light, dark } : undefined;
}
