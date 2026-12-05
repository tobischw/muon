// The CLI's side of the publishing API: publish, yank, settings and sample-rating calls
// against a running server, with errors people can act on.

export const DEFAULT_URL = "http://127.0.0.1:7338/v1";

/** POST a .tgz. `query` carries the import options (publishedAt, downloads). Resolves to the version entry. */
export function publishArchive(baseUrl, token, archive, query = new URLSearchParams()) {
  const search = query.size > 0 ? `?${query}` : "";
  return callApi(baseUrl, token, "POST", `publish${search}`, { body: archive, contentType: "application/gzip" });
}

export function setYanked(baseUrl, token, id, version, yanked, reason) {
  const body = yanked && reason ? JSON.stringify({ reason }) : undefined;
  return callApi(baseUrl, token, "POST", `extensions/${id}/${version}/${yanked ? "yank" : "unyank"}`, { body, contentType: "application/json" });
}

export function updateSettings(baseUrl, token, patch) {
  return callApi(baseUrl, token, "PATCH", "marketplace", { body: JSON.stringify(patch), contentType: "application/json" });
}

/** Replace an extension's sample ratings with `distribution`, `{"5": n, …}` (the reference server only). */
export function setSampleRatings(baseUrl, token, id, distribution) {
  return callApi(baseUrl, token, "PUT", `extensions/${id}/sample-ratings`, { body: JSON.stringify(distribution), contentType: "application/json" });
}

/** Throws an Error with the server's message (and `status` and `code`) on any error response. */
async function callApi(baseUrl, token, method, path, { body, contentType }) {
  const url = `${baseUrl.replace(/\/+$/, "")}/${path}`;
  let response;
  try {
    response = await fetch(url, {
      method,
      body,
      headers: { Authorization: `Bearer ${token}`, ...(body ? { "Content-Type": contentType } : {}) },
    });
  } catch (error) {
    throw new Error(`No marketplace answers at ${baseUrl} (${error.cause?.code ?? error.cause?.message ?? error.message}). Start it with pnpm marketplace.`);
  }
  const text = await response.text();
  let json = null;
  try {
    json = JSON.parse(text);
  } catch {
    // Not JSON: reported below by status.
  }
  if (response.ok) return json;
  const problem = json?.error;
  if (response.status === 401) {
    throw Object.assign(new Error("The server refused the publisher token. Use the one in the server's data dir (--data), or set MUON_MARKETPLACE_TOKEN."), {
      status: 401,
      code: problem?.code,
    });
  }
  const details = problem?.problems?.length ? `\n  ${problem.problems.join("\n  ")}` : "";
  const error = new Error(problem ? `${problem.message}${details}` : `${method} ${url}: HTTP ${response.status}`);
  error.status = response.status;
  error.code = problem?.code;
  throw error;
}
