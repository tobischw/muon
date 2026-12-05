// How image artifacts lay out in the gallery: screenshots by day, newest first, then other images. Pure.
import type { ArtifactFile } from "@/lib/protocol";
import { artifactKind, isScreenshotArtifact } from "./kind";

export interface GallerySection {
  label: string;
  files: ArtifactFile[];
}

export function isImageArtifact(path: string): boolean {
  const kind = artifactKind(path);
  return kind === "image" || kind === "svg";
}

const DAY_MS = 86_400_000;

function startOfDay(at: number): number {
  const d = new Date(at);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
}

/** "Today", "Yesterday", else a short date. */
export function dayLabel(at: number, now: number): string {
  const days = Math.round((startOfDay(now) - startOfDay(at)) / DAY_MS);
  if (days <= 0) return "Today";
  if (days === 1) return "Yesterday";
  return new Date(at).toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric" });
}

/** The thread's images as gallery sections, in display order. Empty sections are left out. */
export function gallerySections(files: readonly ArtifactFile[], now: number): GallerySection[] {
  const images = files.filter((f) => isImageArtifact(f.path)).sort((a, b) => b.modifiedAt - a.modifiedAt);
  const sections: GallerySection[] = [];
  for (const file of images.filter((f) => isScreenshotArtifact(f.path))) {
    const label = dayLabel(file.modifiedAt, now);
    const last = sections.at(-1);
    if (last?.label === label) last.files.push(file);
    else sections.push({ label, files: [file] });
  }
  const others = images.filter((f) => !isScreenshotArtifact(f.path));
  if (others.length > 0) sections.push({ label: sections.length > 0 ? "Other images" : "Images", files: others });
  return sections;
}
