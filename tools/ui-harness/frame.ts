// Puts another harness page in a window frame: /frame.html?page=workspace.html&theme=dark&view=…
// loads workspace.html with every parameter but `page`, so README screenshots look like the app:
//   SCALE=1.8 BUDGET=30000 TRANSPARENT=1 PAGE=frame.html WINDOW=1476,931 \
//     node tools/ui-harness/shoot.mjs docs/images workspace "page=workspace.html&view=overview"
const params = new URLSearchParams(location.search);
if (params.get("theme") === "dark") document.documentElement.classList.add("dark");
const page = params.get("page") ?? "workspace.html";
params.delete("page");
const frame = document.querySelector("iframe")!;
frame.src = `${page}?${params}`;
// A window at rest: no animation caught mid-pulse, no caret in whatever the page focused on load.
frame.addEventListener("load", () => {
  const doc = frame.contentDocument!;
  const still = doc.createElement("style");
  still.textContent = "*, *::before, *::after { animation: none !important; }";
  doc.head.append(still);
  setTimeout(() => (doc.activeElement as HTMLElement | null)?.blur(), 500);
});
