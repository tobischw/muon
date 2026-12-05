// The `appearance.uiFont` setting as a CSS font-family list. Pure.

/** The setting's default: the font that ships with Muon. */
export const DEFAULT_UI_FONT = "Inter";

/** Inter's family name in the bundled @fontsource-variable/inter. */
const SHIPPED_FAMILY = '"Inter Variable"';
const FALLBACK = "ui-sans-serif, system-ui, -apple-system, sans-serif";
/** CSS generic families: written without quotes, or the browser reads them as family names. */
const GENERIC = new Set(["system-ui", "-apple-system", "ui-sans-serif", "ui-serif", "ui-rounded", "ui-monospace", "sans-serif", "serif", "monospace"]);
/** Letters, digits, spaces, dots, underscores and hyphens only: no quotes, `;` or `}` reach the CSS. */
const FAMILY_NAME = /^[\p{L}\p{N} ._-]+$/u;

/**
 * The font-family value for the setting, e.g. "SF Pro Text, Inter" becomes
 * `"SF Pro Text", "Inter Variable", ui-sans-serif, …`. Inter always follows the named fonts, so a
 * font that isn't installed falls back to it. Names with other characters are dropped.
 */
export function uiFontFamily(setting: string): string {
  const families = setting
    .split(",")
    .map((name) => name.trim().replace(/^(["'])(.*)\1$/, "$2").trim())
    .filter((name) => FAMILY_NAME.test(name))
    .map((name) => {
      const lower = name.toLowerCase();
      if (lower === "inter" || lower === "inter variable") return SHIPPED_FAMILY;
      return GENERIC.has(lower) ? lower : `"${name}"`;
    });
  return [...new Set([...families, SHIPPED_FAMILY])].join(", ") + `, ${FALLBACK}`;
}
