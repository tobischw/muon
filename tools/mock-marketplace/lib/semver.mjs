// Just enough semver for marketplace tooling: parse, compare, and ranges made
// of comparators (`>=0.1.0 <0.4.0`), carets, tildes, `*`, x-ranges and `||`.

const VERSION = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?$/;

export function parseVersion(text) {
  const match = VERSION.exec(text);
  if (!match) return null;
  return { major: +match[1], minor: +match[2], patch: +match[3], pre: match[4] ? match[4].split(".") : [] };
}

/** Negative when a < b, positive when a > b, 0 when equal. */
export function compareVersions(a, b) {
  const x = typeof a === "string" ? parseVersion(a) : a;
  const y = typeof b === "string" ? parseVersion(b) : b;
  if (!x || !y) throw new Error(`Not a semver version: ${!x ? a : b}`);
  for (const key of ["major", "minor", "patch"]) {
    if (x[key] !== y[key]) return x[key] - y[key];
  }
  if (!x.pre.length || !y.pre.length) return y.pre.length - x.pre.length;
  for (let i = 0; i < Math.max(x.pre.length, y.pre.length); i++) {
    if (x.pre[i] === undefined) return -1;
    if (y.pre[i] === undefined) return 1;
    const [p, q] = [x.pre[i], y.pre[i]];
    const [pn, qn] = [/^\d+$/.test(p), /^\d+$/.test(q)];
    if (pn && qn && +p !== +q) return +p - +q;
    if (pn !== qn) return pn ? -1 : 1;
    if (p !== q) return p < q ? -1 : 1;
  }
  return 0;
}

/** Whether `version` satisfies `range`. Throws on a range it can't read. */
export function satisfies(version, range) {
  const v = parseVersion(version);
  if (!v) throw new Error(`Not a semver version: ${version}`);
  return range.split("||").some((set) => comparators(set.trim()).every(([op, bound]) => test(v, op, bound)));
}

export function isValidRange(range) {
  try {
    satisfies("0.0.0", range);
    return true;
  } catch {
    return false;
  }
}

function comparators(set) {
  if (set === "" || set === "*" || set === "x") return [];
  return set.split(/[\s,]+/).filter(Boolean).flatMap((part) => {
    const match = /^(>=|<=|>|<|=|\^|~)?v?(.+)$/.exec(part);
    if (!match) throw new Error(`Can't read range part ${part}`);
    const [, op = "=", rest] = match;
    const [major, minor, patch] = rest.split("-")[0].split(".");
    const wild = (x) => x === undefined || x === "x" || x === "*";
    if (wild(major)) return [];
    const base = parseVersion(wild(minor) ? `${major}.0.0` : wild(patch) ? `${major}.${minor}.0` : rest);
    if (!base) throw new Error(`Can't read range part ${part}`);
    if (op === "^") return [[">=", base], ["<", caretUpper(base, wild(minor), wild(patch))]];
    if (op === "~" || (op === "=" && (wild(minor) || wild(patch)))) {
      const upper = wild(minor) ? `${base.major + 1}.0.0` : `${base.major}.${base.minor + 1}.0`;
      return [[">=", base], ["<", parseVersion(upper)]];
    }
    return [[op, base]];
  });
}

/** The first version a caret range excludes: the next breaking release. */
function caretUpper(base, anyMinor, anyPatch) {
  if (base.major > 0 || anyMinor) return parseVersion(`${base.major + 1}.0.0`);
  if (base.minor > 0 || anyPatch) return parseVersion(`0.${base.minor + 1}.0`);
  return parseVersion(`0.0.${base.patch + 1}`);
}

function test(version, op, bound) {
  const c = compareVersions(version, bound);
  switch (op) {
    case ">=":
      return c >= 0;
    case "<=":
      return c <= 0;
    case ">":
      return c > 0;
    case "<":
      return c < 0;
    default:
      return c === 0;
  }
}
