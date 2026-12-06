import { Download } from "lucide-react";
import { DOWNLOAD_URL } from "@site/content";

const SIZES = {
  sm: "h-8 gap-1.5 px-3 text-sm",
  lg: "h-11 gap-2 px-5 text-[15px]",
};

/** The primary action everywhere on the page. */
export function DownloadButton({ size = "lg" }: { size?: keyof typeof SIZES }) {
  return (
    <a
      href={DOWNLOAD_URL}
      download
      className={`inline-flex items-center whitespace-nowrap rounded-lg bg-primary font-medium text-primary-foreground transition-opacity hover:opacity-85 ${SIZES[size]}`}
    >
      <Download className={size === "sm" ? "size-3.5" : "size-4"} strokeWidth={2.25} />
      Download for macOS
    </a>
  );
}
