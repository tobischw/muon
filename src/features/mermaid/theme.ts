// Mermaid's look, derived from the app's color tokens. Pure.
// Monochrome and flat: every gray is a share of the foreground over the background, so a diagram
// reads like the rest of the UI in both themes. Thin strokes, no shadows, Inter at UI sizes.
import type { MermaidConfig } from "mermaid";
import { mix, toHex } from "./color";

/** The CSS tokens a diagram is colored from, as written in index.css. */
export const THEME_TOKENS = ["background", "foreground", "muted-foreground", "ui-font"] as const;
export type ThemeTokens = Record<(typeof THEME_TOKENS)[number], string>;

/** Inter, as tokens.css declares it; used when the `ui-font` token is empty. */
export const FONT_FAMILY = '"Inter Variable", ui-sans-serif, system-ui, -apple-system, sans-serif';

/** The interface font (the `appearance.uiFont` setting), so diagrams use the same type as the app. */
export function fontFamily(tokens: ThemeTokens): string {
  return tokens["ui-font"].trim() || FONT_FAMILY;
}
const FONT_SIZE = 13;
const LABEL_FONT_SIZE = 12;

const RAMP_SHARES = [0.5, 0.36, 0.26, 0.18, 0.12, 0.08];

/** The diagram's grays: each a share of the foreground over the background. */
export function palette(tokens: ThemeTokens) {
  const background = toHex(tokens.background);
  const text = toHex(tokens.foreground, background);
  const ink = (share: number) => mix(text, background, share);
  return {
    background,
    text,
    subtle: toHex(tokens["muted-foreground"], background),
    surface: ink(0.035),
    surfaceStrong: ink(0.08),
    faint: ink(0.1),
    stroke: ink(0.2),
    line: ink(0.42),
    /** Fills for charts that need several (pie slices, mindmap branches), strongest first. */
    ramp: RAMP_SHARES.map(ink),
  };
}
export type Palette = ReturnType<typeof palette>;

/** Mermaid `base` theme variables: flat monochrome nodes and thin strokes. The SVG paints no background. */
export function themeVariables(colors: Palette, dark: boolean, font = FONT_FAMILY): Record<string, string | number | boolean> {
  const { background, text, subtle, surface, surfaceStrong, stroke, faint, line, ramp } = colors;
  const shade = (i: number) => ramp[i % ramp.length];
  return {
    darkMode: dark,
    background,
    fontFamily: font,
    fontSize: `${FONT_SIZE}px`,
    // The neo look's extras, off: a flat stroke, no shadow.
    useGradient: false,
    dropShadow: "none",
    radius: 6,
    strokeWidth: 1,

    textColor: text,
    lineColor: line,
    arrowheadColor: line,
    primaryColor: surface,
    primaryTextColor: text,
    primaryBorderColor: stroke,
    secondaryColor: surfaceStrong,
    secondaryTextColor: text,
    secondaryBorderColor: stroke,
    tertiaryColor: surface,
    tertiaryTextColor: text,
    tertiaryBorderColor: stroke,
    nodeBorder: stroke,
    clusterBkg: background,
    clusterBorder: stroke,
    titleColor: subtle,
    edgeLabelBackground: background,

    // Sequence
    actorBkg: surface,
    actorBorder: stroke,
    actorTextColor: text,
    actorLineColor: stroke,
    signalColor: line,
    signalTextColor: text,
    labelBoxBkgColor: surface,
    labelBoxBorderColor: stroke,
    labelTextColor: text,
    loopTextColor: subtle,
    noteBkgColor: surfaceStrong,
    noteTextColor: text,
    noteBorderColor: stroke,
    activationBkgColor: surfaceStrong,
    activationBorderColor: stroke,
    sequenceNumberColor: background,

    // State
    labelBackgroundColor: background,
    compositeBackground: background,
    compositeTitleBackground: surface,
    compositeBorder: stroke,
    specialStateColor: line,
    innerEndBackground: line,

    // Class and ER
    classText: text,
    relationColor: line,
    relationLabelBackground: background,
    relationLabelColor: subtle,
    attributeBackgroundColorOdd: background,
    attributeBackgroundColorEven: surface,
    rowOdd: background,
    rowEven: surface,

    // Gantt
    sectionBkgColor: surface,
    sectionBkgColor2: background,
    altSectionBkgColor: background,
    gridColor: faint,
    taskBkgColor: surfaceStrong,
    taskBorderColor: stroke,
    taskTextColor: text,
    taskTextLightColor: text,
    taskTextDarkColor: text,
    taskTextOutsideColor: text,
    activeTaskBkgColor: stroke,
    activeTaskBorderColor: line,
    doneTaskBkgColor: surface,
    doneTaskBorderColor: faint,
    critBkgColor: surfaceStrong,
    critBorderColor: text,
    todayLineColor: subtle,
    excludeBkgColor: surface,

    // Pie, mindmap, timeline: gray steps instead of hues.
    pieStrokeColor: background,
    pieStrokeWidth: "1px",
    pieOuterStrokeColor: stroke,
    pieOuterStrokeWidth: "1px",
    pieOpacity: "1",
    pieTitleTextSize: `${FONT_SIZE + 2}px`,
    pieTitleTextColor: text,
    pieSectionTextSize: `${LABEL_FONT_SIZE}px`,
    pieSectionTextColor: text,
    pieLegendTextSize: `${LABEL_FONT_SIZE}px`,
    pieLegendTextColor: text,
    ...Object.fromEntries(Array.from({ length: 12 }, (_, i) => [`pie${i + 1}`, shade(i)])),
    ...Object.fromEntries(Array.from({ length: 12 }, (_, i) => [`cScale${i}`, shade(i + 2)])),
    ...Object.fromEntries(Array.from({ length: 12 }, (_, i) => [`cScaleLabel${i}`, text])),
  };
}

/** Stylesheet overrides for what the theme variables can't reach: weights, sizes, label boxes. */
export function themeCSS({ background, text, subtle, faint, line }: Palette): string {
  return `
    * { filter: none !important; }
    .node .label, .nodeLabel { color: ${text}; }
    .edgeLabel, .edgeLabel p, .edgeLabel span { color: ${subtle}; font-size: ${LABEL_FONT_SIZE}px; background-color: ${background}; }
    .edgeLabel rect, .labelBkg { fill: ${background}; background-color: ${background}; opacity: 1; }
    .cluster-label .nodeLabel, .cluster-label span, .cluster-label p { color: ${subtle}; font-size: ${LABEL_FONT_SIZE}px; font-weight: 500; }
    .flowchart-link, .transition, .relation, .messageLine0, .messageLine1 { stroke-width: 1.25px; }
    .marker, marker path { stroke-width: 1px; }
    .messageText, .loopText, .loopText > tspan, .labelText, .labelText > tspan { font-size: ${LABEL_FONT_SIZE}px !important; }
    .messageText { fill: ${text} !important; }
    .loopLine { stroke: ${line} !important; stroke-width: 1px; stroke-dasharray: 3 3; }
    .actor-line { stroke-width: 1px; }
    text.actor > tspan { font-weight: 500; }
    .sectionTitle, .grid .tick text, .titleText { fill: ${subtle} !important; }
    .titleText { font-size: ${FONT_SIZE + 1}px; font-weight: 500; }
    .mindmap-node line { display: none; }
    [class*="edge-depth"] { stroke-width: 1.5px; }
    .grid .tick line { stroke: ${faint}; }
    .grid path { stroke-width: 0; }
  `;
}

/** The whole Mermaid config for one theme: colors, type, spacing, per diagram. */
export function mermaidConfig(tokens: ThemeTokens, dark: boolean): MermaidConfig {
  const colors = palette(tokens);
  const font = fontFamily(tokens);
  return {
    startOnLoad: false,
    securityLevel: "strict",
    suppressErrorRendering: true,
    theme: "base",
    look: "neo",
    fontFamily: font,
    fontSize: FONT_SIZE,
    themeVariables: themeVariables(colors, dark, font),
    themeCSS: themeCSS(colors),
    flowchart: { curve: "basis", padding: 12, nodeSpacing: 36, rankSpacing: 44, diagramPadding: 8 },
    sequence: {
      mirrorActors: false,
      actorFontFamily: font,
      actorFontSize: FONT_SIZE,
      messageFontFamily: font,
      messageFontSize: LABEL_FONT_SIZE,
      noteFontFamily: font,
      noteFontSize: LABEL_FONT_SIZE,
      boxMargin: 8,
      height: 40,
      width: 120,
      actorMargin: 48,
      messageMargin: 32,
    },
    class: { padding: 8 },
    state: { padding: 8 },
    er: { fontSize: LABEL_FONT_SIZE, entityPadding: 12, minEntityWidth: 96 },
    gantt: {
      fontSize: LABEL_FONT_SIZE,
      sectionFontSize: LABEL_FONT_SIZE,
      barHeight: 22,
      barGap: 6,
      topPadding: 40,
      leftPadding: 72,
      gridLineStartPadding: 32,
      numberSectionStyles: 2,
      useWidth: 760,
      axisFormat: "%b %-d",
    },
  };
}

/** Fits Mermaid's SVG (width 100%, max-width its natural size) into its box, centered. */
export const SVG_FIT = "[&_svg]:mx-auto [&_svg]:block [&_svg]:h-full [&_svg]:w-full";
