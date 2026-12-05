---
name: web-ui
description: Muon's defaults for building or changing a web interface: stack, look, forms, copy.
---
Use these defaults when building or changing a web interface, unless the project already has its own stack, design system or conventions. Those always win.

Stack
- React with TypeScript, Tailwind CSS, shadcn/ui components (add them with the shadcn CLI), lucide-react icons. For a new app, Vite, or Next.js when it needs a server.
- Fonts: Inter for interface text, Geist Mono for code. Bundle them (Fontsource) rather than loading them from a CDN.

Look
- Calm and minimal: a neutral palette, at most one accent, color only for meaning (success, warning, error).
- Consistent spacing on a 4px grid. Hierarchy from size and weight, not color. At most two font weights per view.
- Every state designed: hover, visible keyboard focus, disabled, loading (skeletons for content), empty states with one helpful action, errors next to the field they belong to.
- Light and dark mode from the start, through CSS variables.
- Accessible: a label for every input, full keyboard use, good contrast, prefers-reduced-motion respected. Motion is subtle (fades of 120-200ms) and never decorative.
- Works from 360px wide up.

Forms
- One column, labels above fields, placeholders only when they add information, validation on blur and on submit with specific messages, a primary button that names the action ("Send email", not "Submit"), and a clear success state.

Copy
- Short and specific, in plain words, for the person using it. Buttons say what happens. No filler, exclamation marks or emoji unless asked.

Before you say it's done
- Run it and take screenshots in light and dark mode, and fix what looks off.
