import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./app/App";
import { PaneBoundary } from "./app/PaneBoundary";
import { guardFileDrops } from "./features/chat/attachments/drop";
import "./index.css";

// Re-running this module (hot reload) would otherwise stack a second pair of listeners.
import.meta.hot?.dispose(guardFileDrops());

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {/* Last resort: an error anywhere outside a panel shows here instead of a blank window. */}
    <PaneBoundary>
      <App />
    </PaneBoundary>
  </StrictMode>,
);
