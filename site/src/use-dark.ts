import { useSyncExternalStore } from "react";

const query = () => window.matchMedia("(prefers-color-scheme: dark)");

function subscribe(onChange: () => void) {
  const media = query();
  const update = () => {
    document.documentElement.classList.toggle("dark", media.matches);
    onChange();
  };
  media.addEventListener("change", update);
  return () => media.removeEventListener("change", update);
}

/** Whether the OS is in dark mode. Keeps the `dark` class on <html> in step with it. */
export function useDark(): boolean {
  return useSyncExternalStore(subscribe, () => query().matches);
}
