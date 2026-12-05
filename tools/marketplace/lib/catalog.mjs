// What the read endpoints serve, derived from the store: index entries, the
// static index, the root document, extension documents and category counts
// (docs/marketplace-protocol.md §3 and §6).

const PROTOCOL = "muon-marketplace/1.1";
const SCHEMA_VERSION = 1;

/** The API's paths, relative to the base URL (§6.1). */
const CAPABILITIES = { search: "search", extension: "extensions/{id}", categories: "categories", ratings: "extensions/{id}/ratings" };

/**
 * Every view at the store's current revision.
 * `entries` are what index.json and search list: yanked versions left out,
 * and extensions with nothing else left out entirely. `documents` keep every
 * version, yanked ones flagged. `ratings` holds each rated extension's
 * summary with its sum, for `sort=rating`.
 */
export function catalogView(store) {
  const { settings } = store;
  const verified = new Set(settings.verifiedPublishers);
  const entries = [];
  const documents = new Map();
  const ratings = new Map();
  for (const record of store.records()) {
    const summary = store.ratingSummary(record.id);
    if (summary) ratings.set(record.id, summary);
    const rating = summary && { average: summary.average, count: summary.count };
    documents.set(record.id, entryOf(record, verified, rating, { withYanked: true }));
    const entry = entryOf(record, verified, rating, { withYanked: false });
    if (entry) entries.push(entry);
  }
  const entryById = new Map(entries.map((entry) => [entry.id, entry]));
  // featured ids must be listed in the index (§3.1), so hidden ones drop out.
  const featured = settings.featured.filter((id) => entryById.has(id));
  const index = {
    $schema: "https://muon.dev/schemas/marketplace-index-v1.json",
    schemaVersion: SCHEMA_VERSION,
    name: settings.name,
    displayName: settings.displayName,
    generatedAt: store.changedAt,
    categories: settings.categories,
    featured,
    capabilities: CAPABILITIES,
    extensions: entries,
  };
  const root = {
    schemaVersion: SCHEMA_VERSION,
    protocol: PROTOCOL,
    name: settings.name,
    displayName: settings.displayName,
    extensionCount: entries.length,
    categories: settings.categories,
    featured,
    capabilities: CAPABILITIES,
  };
  const categories = {
    categories: settings.categories.map((category) => ({
      ...category,
      count: entries.filter((entry) => entry.categories.includes(category.id)).length,
    })),
  };
  return { entries, entryById, featured, documents, ratings, index, root, categories };
}

/**
 * An index entry for a record, or null when it has no versions to list.
 * `rating` is its summary, `{average, count}`, or null when nobody rated it.
 * Both views describe the extension by its newest version that isn't yanked,
 * so a document without its yanked versions equals the index entry.
 */
function entryOf(record, verified, rating, { withYanked }) {
  const installable = record.versions.filter((v) => !v.yanked);
  const listed = withYanked ? record.versions : installable;
  if (listed.length === 0) return null;
  const { listing, entry: newest } = installable[0] ?? record.versions[0];
  const publisher = record.id.split(".")[0];
  return {
    id: record.id,
    displayName: listing.displayName,
    description: listing.description,
    publisher: { id: publisher, displayName: listing.publisher, verified: verified.has(publisher) },
    categories: listing.categories,
    keywords: listing.keywords,
    ...(listing.icon ? { icon: listing.icon } : {}),
    downloads: record.downloads,
    ...(rating ? { rating } : {}),
    updatedAt: newest.publishedAt,
    versions: listed.map((v) => (v.yanked ? { ...v.entry, yanked: true } : v.entry)),
  };
}
