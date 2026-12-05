import { useEffect, useRef, useState, type RefObject } from "react";
import { api } from "@/lib/api";
import type { AgentId } from "@/lib/protocol";

export type Asset = { status: "idle" | "loading" | "error" } | { status: "ready"; src: string };

/** Recently read images, so remounting a transcript doesn't re-read them. Oldest first. */
const cache = new Map<string, Promise<string>>();
const CACHE_SIZE = 48;

/**
 * An image as a data: URL, read once and shared. `version` (e.g. a modified time) tells
 * rewrites of the same path apart.
 */
function readAsset(agentId: AgentId, path: string, version: number | string = ""): Promise<string> {
  const key = `${agentId}\0${path}\0${version}`;
  let read = cache.get(key);
  if (!read) {
    read = api.readAsset(agentId, path);
    read.catch(() => cache.delete(key));
    cache.set(key, read);
    const oldest = cache.keys().next().value;
    if (cache.size > CACHE_SIZE && oldest !== undefined) cache.delete(oldest);
  }
  return read;
}

/** Starts reading an image ahead of showing it, e.g. a lightbox's neighbors. */
export function prefetchAsset(agentId: AgentId, path: string, version?: number | string): void {
  readAsset(agentId, path, version).catch(() => undefined);
}

/** Reads an image now. Keeps showing the previous image until the next one is read, so stepping doesn't blink. */
export function useAsset(agentId: AgentId, path: string, version?: number | string): Asset {
  const [asset, setAsset] = useState<Asset>({ status: "loading" });
  useEffect(() => {
    let current = true;
    readAsset(agentId, path, version).then(
      (src) => current && setAsset({ status: "ready", src }),
      () => current && setAsset({ status: "error" }),
    );
    return () => {
      current = false;
    };
  }, [agentId, path, version]);
  return asset;
}

/** Reads an image from the agent's worktree once the element behind `ref` scrolls into view. */
export function useLazyAsset<T extends Element>(
  agentId: AgentId,
  path: string,
  version?: number | string,
): [RefObject<T | null>, Asset] {
  const ref = useRef<T>(null);
  const [asset, setAsset] = useState<Asset>({ status: "idle" });

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    let current = true;
    const observer = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting) return;
      observer.disconnect();
      setAsset({ status: "loading" });
      readAsset(agentId, path, version).then(
        (src) => current && setAsset({ status: "ready", src }),
        () => current && setAsset({ status: "error" }),
      );
    });
    observer.observe(el);
    return () => {
      current = false;
      observer.disconnect();
    };
  }, [agentId, path, version]);

  return [ref, asset];
}
