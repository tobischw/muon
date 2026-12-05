// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from "vitest";
import { useTabs } from "@/features/workspace/tabs-store";
import { browseContributions, showList, useExtensionsView } from "./view";

describe("extensions view", () => {
  beforeEach(() => {
    useExtensionsView.setState({ list: "installed", query: "paper", category: "themes", source: "other", contributes: null });
    useTabs.setState({ tabs: [], activeTabId: null });
  });

  it("browses one contribution kind in the Marketplace, clearing the other filters", () => {
    browseContributions("externalAgents");
    const view = useExtensionsView.getState();
    expect([view.list, view.contributes, view.query, view.category, view.source]).toEqual(["marketplace", "externalAgents", "", null, null]);
    expect(useTabs.getState().activeTabId).not.toBeNull();
  });

  it("keeps the kind across lists, unlike the category", () => {
    browseContributions("themes");
    useExtensionsView.setState({ category: "tools" });
    showList("updates");
    expect(useExtensionsView.getState()).toMatchObject({ list: "updates", contributes: "themes", category: null });
  });
});
