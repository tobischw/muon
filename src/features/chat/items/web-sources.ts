// Web pages in the transcript. Pure.

/** The site a URL is on, without `www.`; the URL itself when it doesn't parse. */
export function hostOf(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return url;
  }
}
