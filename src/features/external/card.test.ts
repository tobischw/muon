import { describe, expect, it } from "vitest";
import { externalAgentSummary } from "@/lib/__fixtures__/protocol/summaries";
import { acceptsMediaType, authLine, cardSummary, freshness, mentionTooltip, problemLine, signatureLabel, unacceptedNote } from "./card";

const card = externalAgentSummary.card!;

describe("agent card lines", () => {
  it("sums up version, provider and transport", () => {
    expect(cardSummary(card)).toBe("v1.2.0 · Acme · A2A 1.0 over JSON-RPC, streams");
    expect(cardSummary({ ...card, version: "", provider: null, endpoint: null })).toBe("");
  });

  it("says what the signature shows", () => {
    expect(signatureLabel(card.signature)).toBe("Signed with key-1 from acme.dev");
    expect(signatureLabel({ state: "unsigned", detail: null })).toBe("Unsigned card");
    expect(signatureLabel({ state: "unverified", detail: "its key couldn't be fetched: HTTP 404" })).toBe(
      "Signed, not verified: its key couldn't be fetched: HTTP 404",
    );
  });

  it("says what credential it needs", () => {
    expect(authLine(card)).toBe("Needs an API key in the X-Api-Key header");
    expect(authLine({ ...card, auth: { needs: "OAuth 2 sign-in", supported: false } })).toBe(
      "Needs OAuth 2 sign-in, which Muon can't send yet",
    );
    expect(authLine({ ...card, auth: { needs: null, supported: true } })).toBeNull();
  });

  it("matches media types like the engine", () => {
    expect(acceptsMediaType([], "image/png")).toBe(true);
    expect(acceptsMediaType(["image/*"], "image/png")).toBe(true);
    expect(acceptsMediaType(["text"], "text/markdown; charset=utf-8")).toBe(true);
    expect(acceptsMediaType(["text/plain"], "image/png")).toBe(false);
  });

  it("lists skills with an example in the mention tooltip", () => {
    expect(mentionTooltip({ description: "Reviews code", card })).toBe(
      'Reviews code\n• Review: Reviews a change (e.g. "Review the cart store")',
    );
    expect(mentionTooltip({ description: "", card: null })).toBe("");
  });

  it("names problems by field and says how fresh the card is", () => {
    expect(problemLine(card.problems[0])).toBe("skills[0].tags is required by A2A");
    expect(freshness(card, card.fetchedAt + 5 * 60_000)).toBe("Read 5 min ago");
    expect(freshness({ ...card, stale: "offline" }, card.fetchedAt + 3 * 3_600_000)).toBe(
      "Couldn't read it now; showing the copy from 3 h ago",
    );
  });
});

describe("unacceptedNote", () => {
  it("warns about attachments a mentioned agent doesn't take", () => {
    const river = { name: "River", card };
    const files = [
      { name: "notes.txt", type: "text/plain" },
      { name: "shot.png", type: "image/png" },
      { name: "app.ts", type: "" },
    ];
    expect(unacceptedNote([river], files)).toBe("River doesn't take shot.png (image/png), so it won't get it.");
    expect(unacceptedNote([{ name: "Mika", card: null }], files)).toBeNull();
  });
});
