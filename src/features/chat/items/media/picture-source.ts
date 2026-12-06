// Which image a `<picture>` shows: the `<source>` for Muon's own light or dark theme, not the OS's.
import { defaultUrlTransform } from "react-markdown";

export interface PictureSource {
  media?: string;
  srcSet?: string;
}

/** The URL of a srcset's first candidate (`a.png 1x, b.png 2x` → `a.png`). */
export function firstSrcsetUrl(srcSet: string): string | undefined {
  return srcSet.trim().split(/\s+/)[0]?.replace(/^,+|,+$/g, "") || undefined;
}

/**
 * The image to show: the first source with no media query or one for the app's color scheme, else
 * the `<img>`'s own. Other media queries (widths) aren't evaluated; those sources are skipped.
 * Unsafe URLs (`javascript:`) come back empty, since srcsets get no protocol check from the sanitizer.
 */
export function pickPictureSrc(sources: PictureSource[], fallback: string | undefined, dark: boolean): string | undefined {
  const scheme = dark ? "dark" : "light";
  const source = sources.find(({ media, srcSet }) => {
    if (!srcSet) return false;
    if (!media?.trim()) return true;
    return media.match(/prefers-color-scheme:\s*(dark|light)/i)?.[1]?.toLowerCase() === scheme;
  });
  const url = (source?.srcSet && firstSrcsetUrl(source.srcSet)) || fallback;
  return url === undefined ? undefined : defaultUrlTransform(url) || undefined;
}
