import { Palette } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useUi } from "@/store/ui";

/** Opens the quick theme picker, for trying themes one after another. */
export function ThemeButton() {
  const openPalette = useUi((s) => s.openPalette);
  return (
    <Button variant="outline" size="sm" onClick={() => openPalette("colorTheme")}>
      <Palette />
      Browse themes
      <span className="text-xs text-muted-foreground">⌘K ⌘T</span>
    </Button>
  );
}
