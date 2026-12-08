// `when` clauses on extension commands and menu items: context keys tested alone, negated with
// `!`, or compared with `==`/`!=` against a plain value, joined by `&&` (tighter) and `||`. Nothing
// is evaluated as code. The engine checks the same grammar when it loads a manifest
// (crates/muon-extensions/src/when.rs); docs/schemas/when-clauses.json holds the shared cases. Pure.

/** What a clause can test, as Muon fills them in. */
export const CONTEXT_KEYS = ["thread.hasBranch", "thread.status", "thread.archived", "file.ext", "file.isFolder", "tab.kind", "project.shared"] as const;

export type ContextKey = (typeof CONTEXT_KEYS)[number];

/** The keys that apply where a clause is evaluated; absent ones are false, or "" when compared. */
export type WhenContext = Partial<Record<ContextKey, string | boolean>>;

const KEY = `(?:${CONTEXT_KEYS.map((k) => k.replace(".", "\\.")).join("|")})`;
const TERM = `\\s*(?:!\\s*${KEY}|${KEY}\\s*(?:==|!=)\\s*[A-Za-z0-9_.-]+|${KEY})\\s*`;
const WHEN = new RegExp(`^${TERM}(?:(?:&&|\\|\\|)${TERM})*$`);
const MAX_LENGTH = 200;

export function isWhenClause(text: string): boolean {
  return text.length <= MAX_LENGTH && WHEN.test(text);
}

function term(text: string, context: WhenContext): boolean {
  const t = text.trim();
  if (t.startsWith("!")) return !context[t.slice(1).trim() as ContextKey];
  const compare = /^(\S+?)\s*(==|!=)\s*(\S+)$/.exec(t);
  if (!compare) return Boolean(context[t as ContextKey]);
  const value = String(context[compare[1] as ContextKey] ?? "");
  return compare[2] === "==" ? value === compare[3] : value !== compare[3];
}

/**
 * Whether `when` holds in `context`. No clause always holds; one that isn't valid never does (the
 * engine refuses such manifests, so this only guards against a stale or hand-made one).
 */
export function whenHolds(when: string | null | undefined, context: WhenContext): boolean {
  if (when === null || when === undefined) return true;
  if (!isWhenClause(when)) return false;
  return when.split("||").some((clause) => clause.split("&&").every((t) => term(t, context)));
}

/** "md" for `notes/a.MD`; "" for a name without one. */
export function fileExt(path: string): string {
  const name = path.split("/").pop() ?? "";
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
}
