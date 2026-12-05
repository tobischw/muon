import { Play, Rocket } from "lucide-react";
import { describe, expect, it } from "vitest";
import { widgetIcon } from "./icons";

describe("widgetIcon", () => {
  it("maps allowed names, loosely written", () => {
    expect(widgetIcon("play")).toBe(Play);
    expect(widgetIcon(" Rocket ")).toBe(Rocket);
  });

  it("ignores unknown names and inherited keys", () => {
    expect(widgetIcon("skull")).toBeNull();
    expect(widgetIcon("constructor")).toBeNull();
    expect(widgetIcon(null)).toBeNull();
  });
});
