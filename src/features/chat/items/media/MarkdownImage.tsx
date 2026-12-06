import { useContext, useState, type ComponentProps, type ComponentType } from "react";
import type { ExtraProps } from "react-markdown";
import type { AgentId } from "@/lib/protocol";
import { usePrefersDark } from "@/hooks/use-prefers-dark";
import { revealImage } from "@/lib/motion";
import { FileLink } from "./FileLink";
import { MarkdownFileContext } from "./markdown-file";
import { pickPictureSrc, type PictureSource } from "./picture-source";
import { isExternalRef, resolveRelative } from "./relative-path";
import { useLazyAsset } from "./use-asset";
import { useWorktreeAgent } from "./worktree";

/** React's types leave out `align`, which READMEs use to float images. */
type ImgProps = ComponentProps<"img"> & { align?: string };
type ImageProps = ImgProps & ExtraProps;
type HastElement = NonNullable<ExtraProps["node"]>;

/**
 * An image in markdown (`![]()` or `<img>`). In a markdown file, relative paths are read from the
 * file's own folder in its worktree or artifacts; ones that climb out of it show their alt text.
 */
export function MarkdownImage({ node: _node, src, alt, title, width, height, align }: ImageProps) {
  const file = useContext(MarkdownFileContext);
  const agentId = useWorktreeAgent();
  const url = typeof src === "string" ? src : undefined;
  const attributes = { alt, title, width, height, align };

  if (file !== null && agentId && url && !isExternalRef(url)) {
    const path = resolveRelative(file, url);
    if (!path) return <span title={url}>{alt}</span>;
    return <LocalImage key={path} agentId={agentId} path={path} {...attributes} />;
  }
  return <img src={url} {...attributes} className="markdown-image" />;
}

/** A file's image, read once it scrolls into view; a link to the file if it can't be shown. */
function LocalImage({ agentId, path, ...attributes }: ImgProps & { agentId: AgentId; path: string }) {
  const [ref, asset] = useLazyAsset<HTMLSpanElement>(agentId, path);
  const [broken, setBroken] = useState(false);

  if (asset.status === "error" || broken) {
    return <FileLink fileRef={{ path }}>{attributes.alt || path}</FileLink>;
  }
  if (asset.status === "ready") {
    return (
      <img
        src={asset.src}
        {...attributes}
        onLoad={revealImage}
        onError={() => setBroken(true)}
        className="fade-on-load markdown-image"
      />
    );
  }
  // Holds the image's width while it loads, so a full-width hero doesn't jump the text below it.
  const width = attributes.width === undefined ? undefined : /^\d+$/.test(String(attributes.width)) ? `${attributes.width}px` : String(attributes.width);
  return <span ref={ref} role="img" aria-label={attributes.alt} className="markdown-image-pending" style={{ width }} />;
}

/**
 * A `<picture>` shows the `<source>` for Muon's theme (light or dark), not the OS's, falling back
 * to its `<img>`. `Image` draws the choice, so text that mustn't load images can show a link instead.
 */
export function Picture({ node, Image }: ExtraProps & { Image: ComponentType<ImgProps> }) {
  const dark = usePrefersDark();
  const elements = node ? descendants(node) : [];
  const img = elements.find((el) => el.tagName === "img")?.properties ?? {};
  const sources: PictureSource[] = elements
    .filter((el) => el.tagName === "source")
    .map(({ properties }) => ({ media: stringOf(properties.media), srcSet: listOf(properties.srcSet) }));
  const src = pickPictureSrc(sources, stringOf(img.src), dark);
  if (!src) return null;
  return (
    <Image
      src={src}
      alt={stringOf(img.alt)}
      title={stringOf(img.title)}
      width={sizeOf(img.width)}
      height={sizeOf(img.height)}
      align={stringOf(img.align)}
    />
  );
}

function descendants(node: HastElement): HastElement[] {
  return node.children.flatMap((child) => (child.type === "element" ? [child, ...descendants(child)] : []));
}

const stringOf = (value: unknown) => (typeof value === "string" ? value : undefined);
const sizeOf = (value: unknown) => (typeof value === "string" || typeof value === "number" ? value : undefined);
/** hast keeps a srcset as its comma-separated candidates. */
const listOf = (value: unknown) => (Array.isArray(value) ? value.join(", ") : stringOf(value));
