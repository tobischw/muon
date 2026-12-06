import { describe, expect, it } from "vitest";
import { addressOf, addressToUrl, hostOf } from "./address";

const searched = (q: string) => `https://duckduckgo.com/?q=${encodeURIComponent(q)}`;

describe("addressToUrl", () => {
  it("loads web addresses as typed", () => {
    expect(addressToUrl("https://example.com/a?b=1")).toBe("https://example.com/a?b=1");
    expect(addressToUrl("  http://localhost:5173  ")).toBe("http://localhost:5173/");
  });

  it("adds https to bare hosts and http to this machine", () => {
    expect(addressToUrl("example.com")).toBe("https://example.com/");
    expect(addressToUrl("docs.rs/serde/latest")).toBe("https://docs.rs/serde/latest");
    expect(addressToUrl("localhost:3000/app")).toBe("http://localhost:3000/app");
    expect(addressToUrl("127.0.0.1:8080")).toBe("http://127.0.0.1:8080/");
    expect(addressToUrl("localhost")).toBe("http://localhost/");
  });

  it("reads a lone port as localhost", () => {
    expect(addressToUrl(":5173")).toBe("http://localhost:5173/");
    expect(addressToUrl(":5173/docs")).toBe("http://localhost:5173/docs");
  });

  it("searches for everything else", () => {
    expect(addressToUrl("tauri child webview")).toBe(searched("tauri child webview"));
    expect(addressToUrl("react")).toBe(searched("react"));
    expect(addressToUrl("what is example.com")).toBe(searched("what is example.com"));
  });

  it("never loads other schemes", () => {
    expect(addressToUrl("javascript:alert(1)")).toBe(searched("javascript:alert(1)"));
    expect(addressToUrl("file:///etc/passwd")).toBe(searched("file:///etc/passwd"));
    expect(addressToUrl("tauri://localhost/")).toBe(searched("tauri://localhost/"));
  });

  it("does nothing for nothing", () => {
    expect(addressToUrl("   ")).toBeNull();
  });

  it("keeps about:blank", () => {
    expect(addressToUrl("about:blank")).toBe("about:blank");
  });
});

describe("addressOf and hostOf", () => {
  it("shows a blank page as an empty field", () => {
    expect(addressOf("about:blank")).toBe("");
    expect(addressOf(undefined)).toBe("");
    expect(addressOf("https://example.com/")).toBe("https://example.com/");
  });

  it("names a page by its host", () => {
    expect(hostOf("http://localhost:5173/a")).toBe("localhost:5173");
    expect(hostOf("about:blank")).toBeNull();
    expect(hostOf("nope")).toBeNull();
  });
});
