// Server-side search (docs/marketplace-protocol.md §6.2): parameters,
// relevance, filters, a total order for every sort, and page numbers.

import { contributesAny, parseKinds, runsOn } from "../../mock-marketplace/lib/contributes.mjs";
import { parseVersion } from "../../mock-marketplace/lib/semver.mjs";
import { ApiError } from "./http.mjs";
import { bayesianScore } from "./ratings.mjs";

const SORTS = ["relevance", "downloads", "updated", "name", "rating"];
const PAGE_SIZE = { default: 20, max: 50 };

/**
 * What each term scores against an entry; an entry's relevance is the sum
 * over the terms. A field scores its higher value when the term is a whole
 * word there, the lower one when it only starts a word.
 */
const SCORE = {
  exact: 100, // the id, the id's name part or the display name
  namePrefix: 50, // the display name starts with the term
  nameWord: [30, 25], // a word of the display name or of the id's name part
  keyword: [20, 15],
  publisher: [15, 12], // the publisher's id or display name
  description: [10, 8],
};

/** Parsed and checked search parameters. Unknown parameters are ignored. */
export function parseSearchParams(params) {
  const sort = params.get("sort") || "relevance";
  if (!SORTS.includes(sort)) throw badRequest(`sort must be one of ${SORTS.join(", ")}`);
  const muon = params.get("muon") || null;
  if (muon && !parseVersion(muon)) throw badRequest(`muon must be a version like 0.3.1, not "${muon}"`);
  return {
    q: params.get("q") ?? "",
    category: params.get("category") || null,
    publisher: params.get("publisher") || null,
    contributes: parseKinds(params.get("contributes")),
    muon,
    sort,
    page: positiveInteger(params, "page", 1),
    pageSize: Math.min(PAGE_SIZE.max, positiveInteger(params, "pageSize", PAGE_SIZE.default)),
  };
}

/**
 * One page of results over index entries.
 * @param {object[]} entries what index.json lists
 * @param {string[]} featured ids listed first when browsing
 * @param {Map<string, {count: number, sum: number}>} ratings rated extensions' summaries, for `sort=rating`
 */
export function search(entries, featured, query, ratings = new Map()) {
  const terms = query.q.toLowerCase().split(/\s+/).filter(Boolean);
  const scored = entries
    .filter((entry) => passesFilters(entry, query))
    .map((entry) => ({ entry, score: terms.length > 0 ? relevance(entry, terms) : 0 }))
    .filter(({ score }) => terms.length === 0 || score > 0);
  scored.sort(comparator(query.sort, terms.length > 0, featured, ratings));
  const start = (query.page - 1) * query.pageSize;
  const result = {
    items: scored.slice(start, start + query.pageSize).map(({ entry }) => entry),
    total: scored.length,
    page: query.page,
    pageSize: query.pageSize,
  };
  if (start + query.pageSize < scored.length) result.nextPage = query.page + 1;
  return result;
}

/**
 * The entry's score for the query, 0 when a term matches nothing. Every term
 * must match; the last one may match the start of a word, so results follow
 * what someone is typing, while earlier terms match whole words.
 */
export function relevance(entry, terms) {
  let total = 0;
  for (const [i, term] of terms.entries()) {
    const score = termScore(entry, term, i === terms.length - 1);
    if (score === 0) return 0;
    total += score;
  }
  return total;
}

function termScore(entry, term, asPrefix) {
  const name = entry.displayName.toLowerCase();
  const idName = entry.id.split(".")[1];
  if (term === entry.id || term === idName || term === name) return SCORE.exact;
  const nameStart = wordAt(name, 0, term);
  if (nameStart === "word" || (nameStart === "prefix" && asPrefix)) return SCORE.namePrefix;
  let best = 0;
  const field = (text, [wordScore, prefixScore]) => {
    const match = wordMatch(text.toLowerCase(), term);
    if (match === "word") best = Math.max(best, wordScore);
    else if (match === "prefix" && asPrefix) best = Math.max(best, prefixScore);
  };
  field(name, SCORE.nameWord);
  field(idName, SCORE.nameWord);
  for (const keyword of entry.keywords ?? []) field(keyword, SCORE.keyword);
  field(entry.publisher.id, SCORE.publisher);
  field(entry.publisher.displayName, SCORE.publisher);
  field(entry.description, SCORE.description);
  return best;
}

/** "word" when `term` is a whole word somewhere in `text`, "prefix" when it only starts one, else null. */
function wordMatch(text, term) {
  let best = null;
  for (let at = text.indexOf(term); at !== -1; at = text.indexOf(term, at + 1)) {
    const match = wordAt(text, at, term);
    if (match === "word") return match;
    best ??= match;
  }
  return best;
}

function wordAt(text, at, term) {
  if (!text.startsWith(term, at) || (at > 0 && isWordCharacter(text[at - 1]))) return null;
  const end = at + term.length;
  return end === text.length || !isWordCharacter(text[end]) ? "word" : "prefix";
}

function isWordCharacter(character) {
  return /[\p{L}\p{N}]/u.test(character);
}

function passesFilters(entry, { category, publisher, contributes, muon }) {
  if (category && !entry.categories.includes(category)) return false;
  if (publisher && entry.publisher.id !== publisher) return false;
  if (muon && !entry.versions.some((version) => runsOn(muon, version.engines.muon))) return false;
  return contributesAny(entry, contributes, muon);
}

/** Each sort's order, falling back to name and then id so it is total and pages never overlap. */
function comparator(sort, hasTerms, featured, ratings) {
  const byName = (a, b) => compareText(a.entry.displayName.toLowerCase(), b.entry.displayName.toLowerCase()) || compareText(a.entry.id, b.entry.id);
  const byDownloads = (a, b) => (b.entry.downloads ?? 0) - (a.entry.downloads ?? 0);
  switch (sort) {
    case "downloads":
      return (a, b) => byDownloads(a, b) || byName(a, b);
    case "updated":
      return (a, b) => timeOf(b.entry.updatedAt) - timeOf(a.entry.updatedAt) || byName(a, b);
    case "name":
      return byName;
    case "rating":
      // Rated entries first, by Bayesian score, then by more ratings; unrated ones after them.
      return (a, b) => {
        const [x, y] = [ratings.get(a.entry.id), ratings.get(b.entry.id)];
        if (!x || !y) return (x ? -1 : y ? 1 : 0) || byName(a, b);
        return bayesianScore(y) - bayesianScore(x) || y.count - x.count || byName(a, b);
      };
    default: {
      if (hasTerms) return (a, b) => b.score - a.score || byDownloads(a, b) || byName(a, b);
      // Browse order: featured ids first in their listed order, then by downloads.
      const rank = (item) => {
        const position = featured.indexOf(item.entry.id);
        return position === -1 ? featured.length : position;
      };
      return (a, b) => rank(a) - rank(b) || byDownloads(a, b) || byName(a, b);
    }
  }
}

function timeOf(dateTime) {
  return Date.parse(dateTime ?? "") || 0;
}

function compareText(a, b) {
  return a < b ? -1 : a > b ? 1 : 0;
}

function positiveInteger(params, name, fallback) {
  const text = params.get(name);
  if (text === null || text === "") return fallback;
  const value = Number(text);
  if (!/^\d+$/.test(text) || !Number.isSafeInteger(value) || value < 1) throw badRequest(`${name} must be a whole number of at least 1`);
  return value;
}

function badRequest(message) {
  return new ApiError(400, "bad_request", message);
}
