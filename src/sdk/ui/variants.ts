// Attribute values to muon.css classes for <muon-button>. Unknown values fall back to the
// default rather than producing a class that doesn't exist.

export const BUTTON_VARIANTS = ["default", "primary", "secondary", "outline", "ghost", "destructive", "link"] as const;
export const BUTTON_SIZES = ["default", "xs", "sm", "lg", "icon", "icon-xs", "icon-sm", "icon-lg"] as const;

export type ButtonVariant = (typeof BUTTON_VARIANTS)[number];
export type ButtonSize = (typeof BUTTON_SIZES)[number];

function oneOf<T extends string>(options: readonly T[], value: string | null): T | null {
  const normalized = value?.trim().toLowerCase() ?? "";
  return options.find((option) => option === normalized) ?? null;
}

/** The class list for a button with these `variant` and `size` attributes. */
export function buttonClass(variant: string | null, size: string | null): string {
  const classes = ["m-button"];
  const v = oneOf(BUTTON_VARIANTS, variant);
  const s = oneOf(BUTTON_SIZES, size);
  // "default" and "primary" are the same look; the base class already draws it.
  if (v && v !== "default" && v !== "primary") classes.push(`m-button-${v}`);
  if (s && s !== "default") classes.push(`m-button-${s}`);
  return classes.join(" ");
}
