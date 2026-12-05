// Atomic writes: a crash or a concurrent reader never sees half a file,
// because the new content goes to a temporary file that is then renamed over
// the old one (rename is atomic within a file system).

import { randomBytes } from "node:crypto";
import { renameSync, rmSync, writeFileSync } from "node:fs";

export function writeFileAtomic(path, data, { mode = 0o644 } = {}) {
  const temporary = `${path}.${randomBytes(6).toString("hex")}.tmp`;
  try {
    writeFileSync(temporary, data, { mode });
    renameSync(temporary, path);
  } catch (error) {
    rmSync(temporary, { force: true });
    throw error;
  }
}

export function writeJsonAtomic(path, value) {
  writeFileAtomic(path, `${JSON.stringify(value, null, 2)}\n`);
}
