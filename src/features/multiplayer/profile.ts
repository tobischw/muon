// Your picture for shared projects (Settings → Multiplayer): what may be picked before it goes to
// the engine, which crops, shrinks and re-encodes it (crates/muon-core/src/avatar.rs). Pure.

/** The image types a picture is made from. */
export const PICTURE_TYPES = ["image/png", "image/jpeg", "image/gif", "image/webp"] as const;

/** The largest file taken, as the engine checks it too. */
export const MAX_PICTURE_FILE = 20 * 1024 * 1024;

/** Why `file` can't be a picture, in one line; null when it can. */
export function pictureFileProblem(file: { type: string; size: number }): string | null {
  if (!(PICTURE_TYPES as readonly string[]).includes(file.type)) return "Pick a PNG, JPEG, GIF or WebP image.";
  if (file.size > MAX_PICTURE_FILE) return "That file is over 20 MB. Pick a smaller picture.";
  return null;
}

/** The first image among dropped or picked files, else the first file, so its problem can be said. */
export function pictureFile<F extends { type: string }>(files: readonly F[]): F | null {
  return files.find((f) => f.type.startsWith("image/")) ?? files[0] ?? null;
}
