// Where the user wants each kind of panel: dragged somewhere other than its home, the next one of
// its kind opens there too, until "Reset panel places". Kept in localStorage, for every tab.
import { create } from "zustand";
import { loadPanelPlaces, savePanelPlaces } from "./layout-storage";
import type { PanelSpec } from "./panels";
import type { Area } from "./placement-homes";

const AREAS: readonly Area[] = ["sidebar", "center", "bottom"];

/** Panels that open the same way share a place: by kind, and each extension panel on its own. */
export function placeKey(spec: PanelSpec): string {
  return spec.kind === "extension" ? `extension:${spec.extensionId}/${spec.panelId}` : spec.kind;
}

/** `places` with `key` put in `area`; back at its `home`, it's forgotten, since that's the default. */
export function withPlace(places: Readonly<Record<string, Area>>, key: string, area: Area, home: Area): Record<string, Area> {
  const rest = Object.fromEntries(Object.entries(places).filter(([k]) => k !== key));
  return area === home ? rest : { ...rest, [key]: area };
}

function readPlaces(): Record<string, Area> {
  return Object.fromEntries(Object.entries(loadPanelPlaces()).filter(([, area]) => AREAS.includes(area as Area))) as Record<string, Area>;
}

interface PlacesStore {
  places: Record<string, Area>;
}

export const usePanelPlaces = create<PlacesStore>(() => ({ places: readPlaces() }));

/** The area the user last dragged this kind of panel to, if not its home. */
export function rememberedPlace(spec: PanelSpec): Area | undefined {
  return usePanelPlaces.getState().places[placeKey(spec)];
}

export function rememberPlace(spec: PanelSpec, area: Area, home: Area): void {
  const places = withPlace(usePanelPlaces.getState().places, placeKey(spec), area, home);
  usePanelPlaces.setState({ places });
  savePanelPlaces(places);
}

/** Every kind opens at its home again. */
export function resetPanelPlaces(): void {
  usePanelPlaces.setState({ places: {} });
  savePanelPlaces({});
}
