// What each browser page is showing, as its webview reports it (src-tauri/src/browser).
import { create } from "zustand";
import { onBrowserPage, type BrowserPageEvent } from "@/lib/api";

export interface PageState {
  url: string | null;
  title: string | null;
  loading: boolean;
  favicon: string | null;
  /** Null when the page can't tell (no Navigation API): the buttons stay enabled. */
  canGoBack: boolean | null;
  canGoForward: boolean | null;
  /** Why the page couldn't open, until it next loads. */
  error: string | null;
}

export const BLANK_PAGE: PageState = {
  url: null,
  title: null,
  loading: false,
  favicon: null,
  canGoBack: null,
  canGoForward: null,
  error: null,
};

/** Folds one report into a page's state. A load of another address drops the old title and icon. Pure. */
export function applyPageEvent(page: PageState, event: BrowserPageEvent): PageState {
  const elsewhere = event.loading === true && event.url !== undefined && event.url !== page.url;
  return {
    url: event.url ?? page.url,
    title: event.title ?? (elsewhere ? null : page.title),
    loading: event.loading ?? page.loading,
    favicon: event.favicon ?? (elsewhere ? null : page.favicon),
    canGoBack: event.canGoBack ?? page.canGoBack,
    canGoForward: event.canGoForward ?? page.canGoForward,
    error: event.loading === true ? null : page.error,
  };
}

interface PagesStore {
  pages: Record<string, PageState>;
  update: (id: string, change: (page: PageState) => PageState) => void;
  forget: (id: string) => void;
}

export const usePages = create<PagesStore>((set) => ({
  pages: {},
  update: (id, change) => set((s) => ({ pages: { ...s.pages, [id]: change(s.pages[id] ?? BLANK_PAGE) } })),
  forget: (id) =>
    set((s) => {
      const { [id]: _, ...rest } = s.pages;
      return { pages: rest };
    }),
}));

export function usePage(id: string): PageState {
  return usePages((s) => s.pages[id] ?? BLANK_PAGE);
}

let listening: Promise<unknown> | null = null;

/** Starts following page reports, once. */
export function followPages(): void {
  listening ??= onBrowserPage((event) => usePages.getState().update(event.id, (page) => applyPageEvent(page, event)));
}
