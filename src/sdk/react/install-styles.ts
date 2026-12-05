// react.js's components are styled with Tailwind utilities; they ship inside react.js and go
// into the page once, next to muon.css (linked here if the page doesn't have it yet).
import reactCss from "../styles/react.css?inline";
import { ensureStyles } from "../shared/runtime";

ensureStyles();
if (!document.querySelector("style[data-muon-react]")) {
  const style = document.createElement("style");
  style.dataset.muonReact = "";
  style.textContent = reactCss;
  document.head.append(style);
}
