// Seeding: publish the mock marketplace's sample extensions to a running
// server, with made-up sample ratings, so a fresh local marketplace has
// something in it.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { isClaudeCodePlugin } from "../../mock-marketplace/lib/manifest.mjs";
import { packExtension } from "../../mock-marketplace/pack.mjs";
import { publishArchive, setSampleRatings, updateSettings } from "./client.mjs";

const MOCK_DIR = fileURLToPath(new URL("../../mock-marketplace/", import.meta.url));
export const SAMPLE_EXTENSIONS = join(MOCK_DIR, "extensions");
const SAMPLE_CATALOG = join(MOCK_DIR, "catalog.json");
const SAMPLE_RATINGS = fileURLToPath(new URL("../sample-ratings.json", import.meta.url));

/**
 * Publish every Muon extension folder in `extensionsDir`. Versions already
 * published are skipped, so seeding twice changes nothing.
 *
 * From the mock's catalog.json it carries over each version's publish date
 * and each extension's download count (as the starting count of a new
 * extension), and sets `featured` and `verifiedPublishers` to the catalog's.
 * Its name, display name and categories stay the local marketplace's own.
 *
 * Then it sets the sample ratings in sample-ratings.json on the extensions it
 * published or found. They replace only earlier sample ratings, never real ones.
 * @returns {Promise<{published: string[], existing: string[], skipped: string[], rated: string[]}>}
 */
export async function seedMarketplace({
  url,
  token,
  extensionsDir = SAMPLE_EXTENSIONS,
  catalog = readJson(SAMPLE_CATALOG),
  ratings = readJson(SAMPLE_RATINGS).ratings,
  log = () => {},
}) {
  const result = { published: [], existing: [], skipped: [], rated: [] };
  const seeded = new Set();
  const folders = readdirSync(extensionsDir, { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .map((entry) => entry.name)
    .sort();
  for (const folder of folders) {
    const path = join(extensionsDir, folder);
    if (isClaudeCodePlugin(path)) {
      result.skipped.push(folder);
      log(`skipped ${folder} (a Claude Code plugin: install it from its folder)`);
      continue;
    }
    const packed = packExtension(path);
    const { id, version } = packed.manifest;
    const history = catalog.extensions?.[id] ?? {};
    const query = new URLSearchParams();
    if (history.published?.[version]) query.set("publishedAt", history.published[version]);
    if (history.downloads) query.set("downloads", String(history.downloads));
    seeded.add(id);
    try {
      await publishArchive(url, token, packed.archive, query);
      result.published.push(`${id}@${version}`);
      log(`published ${id} ${version}`);
    } catch (error) {
      if (error.status === undefined) throw error; // The server isn't reachable: nothing about this extension.
      if (error.status !== 409) throw new Error(`${id} ${version}: ${error.message}`);
      result.existing.push(`${id}@${version}`);
      log(`already published: ${id} ${version}`);
    }
  }
  await updateSettings(url, token, { featured: catalog.featured ?? [], verifiedPublishers: catalog.verifiedPublishers ?? [] });
  for (const [id, distribution] of Object.entries(ratings)) {
    if (!seeded.has(id)) continue;
    const { samples } = await setSampleRatings(url, token, id, distribution);
    result.rated.push(id);
    log(`sample ratings: ${id} (${samples})`);
  }
  return result;
}

function readJson(path) {
  return JSON.parse(readFileSync(path, "utf8"));
}
