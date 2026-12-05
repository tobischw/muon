// Star ratings (docs/marketplace-protocol.md, server API "Ratings"): checking
// a rating, an extension's summary, the Bayesian score `sort=rating` ranks by,
// and the made-up sample ratings `seed` adds to the demo marketplace.

import { ApiError } from "./http.mjs";

/**
 * The prior of the Bayesian average: every extension starts with `weight`
 * imaginary ratings of `mean` stars, so a handful of ratings can't outrank
 * many. With these, one 5-star rating scores 3.75 and 200 averaging 4.6
 * score about 4.57.
 */
export const PRIOR = { weight: 5, mean: 3.5 };

/** Muon sends a v4 UUID; any opaque id of this shape is accepted. */
const CLIENT_ID = /^[A-Za-z0-9-]{8,64}$/;
/** Clients whose ratings `seed` owns. */
export const SAMPLE_PREFIX = "sample-";
const MAX_SAMPLES = 9999;

/** A POSTed rating, checked: `{stars, version, client}`. Whether the version exists is the store's call. */
export function parseRating(body) {
  if (typeof body !== "object" || body === null || Array.isArray(body)) throw badRequest("Send a JSON object with stars, version and client");
  const { stars, version, client } = body;
  if (!Number.isInteger(stars) || stars < 1 || stars > 5) throw badRequest("stars must be a whole number from 1 to 5");
  if (typeof version !== "string" || version === "") throw badRequest("version must be the version being rated");
  checkClient(client);
  return { stars, version, client };
}

export function checkClient(client) {
  if (typeof client !== "string" || !CLIENT_ID.test(client)) throw badRequest("client must be an id of 8 to 64 letters, digits and dashes");
  return client;
}

/**
 * An extension's ratings, `{client: {stars}}`, summed up: `average` rounded to
 * one decimal for entries, `sum` for ranking. null when nobody rated it.
 */
export function summarize(ratings) {
  const stars = Object.values(ratings ?? {}).map((r) => r.stars);
  if (stars.length === 0) return null;
  const sum = stars.reduce((a, b) => a + b, 0);
  return { average: Math.round((sum / stars.length) * 10) / 10, count: stars.length, sum };
}

/** What `sort=rating` ranks by: `(C·m + sum) / (C + n)` with C and m from PRIOR. */
export function bayesianScore({ count, sum }) {
  return (PRIOR.weight * PRIOR.mean + sum) / (PRIOR.weight + count);
}

/**
 * The sample ratings for one distribution, `{"5": n, …, "1": n}`, under the
 * clients `sample-0001`, `sample-0002`, …, highest stars first.
 * @returns {{client: string, stars: number}[]}
 */
export function sampleRatings(distribution) {
  if (typeof distribution !== "object" || distribution === null || Array.isArray(distribution)) {
    throw badRequest('Send counts by stars, e.g. {"5": 12, "4": 3}');
  }
  const counts = [5, 4, 3, 2, 1].map((stars) => [stars, distribution[stars] ?? 0]);
  for (const key of Object.keys(distribution)) if (!/^[1-5]$/.test(key)) throw badRequest(`"${key}" isn't a number of stars from 1 to 5`);
  if (counts.some(([, n]) => !Number.isInteger(n) || n < 0)) throw badRequest("Each count must be a whole number");
  const total = counts.reduce((sum, [, n]) => sum + n, 0);
  if (total > MAX_SAMPLES) throw badRequest(`At most ${MAX_SAMPLES} sample ratings per extension`);
  const samples = [];
  for (const [stars, n] of counts) {
    for (let i = 0; i < n; i++) samples.push({ client: `${SAMPLE_PREFIX}${String(samples.length + 1).padStart(4, "0")}`, stars });
  }
  return samples;
}

function badRequest(message) {
  return new ApiError(400, "bad_request", message);
}
