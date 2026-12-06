import { Globe } from "lucide-react";
import { useState } from "react";

/** A page's icon, or a globe when it has none or it doesn't load. */
export function Favicon({ src, className }: { src: string | null | undefined; className?: string }) {
  const [failed, setFailed] = useState<string | null>(null);
  if (!src || failed === src) return <Globe className={className} />;
  return <img src={src} alt="" draggable={false} onError={() => setFailed(src)} className={className} />;
}
