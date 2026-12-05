import { DitherArt } from "./DitherArt";
import { orbScene } from "./scenes";

/** Muon's mark: the dithered orb from the app icon, still. `size` is in CSS pixels. */
export function MuonMark({ size = 64, className }: { size?: 32 | 64 | 128; className?: string }) {
  return <DitherArt scene={orbScene} cells={64} scale={size / 64} animate={false} label="Muon" className={className} />;
}
