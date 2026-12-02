// digup-footer — the summary line the shell reads from the results slice: the engine's counts,
// the weaker fold, the helper's error, the indexing counts, and the Calendar window the answer
// ran on (`taken_from`, METADATA.md §3 — the engine's own words, relayed: the z's and the counts
// are that window's, and the line says so).
import { describe, expect, it } from "vitest";
import "./digup-footer.js";

const results = (patch = {}) => ({
  phase: "meaning", strong: [{ media_id: "m1" }], weaker: [], groups: [],
  hitsById: new Map(), showWeaker: false, selection: "m1", lastReply: null, ...patch,
});

async function lineOf(el) {
  document.body.append(el);
  await el.updateComplete;
  // The summary is the span's text (the shadow root's `textContent` carries the style chunk).
  return el.shadowRoot.querySelector("span").textContent;
}

describe("digup-footer", () => {
  it("the counts, the weaker fold, and the helper's own words", async () => {
    const plain = document.createElement("digup-footer");
    plain.results = results();
    expect(await lineOf(plain)).toBe("1 result");
    plain.remove();

    const folded = document.createElement("digup-footer");
    folded.results = results({ weaker: [{ media_id: "m2" }, { media_id: "m3" }] });
    expect(await lineOf(folded)).toBe("1 result · 2 weaker");
    folded.remove();

    const words = document.createElement("digup-footer");
    words.results = results({ phase: "wordsOnly" });
    expect(await lineOf(words)).toBe("Words only: meaning search isn't available");
    words.remove();

    const failed = document.createElement("digup-footer");
    failed.results = results();
    failed.error = "the engine refused";
    expect(await lineOf(failed)).toBe("The server's helper: the engine refused");
    failed.remove();
  });

  // The Calendar window (round thirteen, 2026-12-01): the engine spells the window it ran on in
  // `taken_from` (its epochs and their days in the machine's zone). The footer relays it, so a
  // window's 12 results never read as the field's 12.
  it("the window the answer ran on rides the line, in the engine's spelling", async () => {
    const scoped = document.createElement("digup-footer");
    scoped.results = results({
      strong: [{ media_id: "m1" }, { media_id: "m2" }],
      lastReply: { taken_from: { from: 1_641_000_000, to: 1_672_400_000,
                                 from_day: "2022-01-01", to_day: "2022-12-31" } },
    });
    expect(await lineOf(scoped)).toBe("Taken 2022-01-01 → 2022-12-31 · 2 results");
    scoped.remove();

    // No window on the answer: the line is the plain counts (the field-less verb, unchanged).
    const open = document.createElement("digup-footer");
    open.results = results();
    expect(await lineOf(open)).toBe("1 result");
    open.remove();

    // An answer that failed is the helper's words, not a window's counts.
    const failed = document.createElement("digup-footer");
    failed.results = results({ lastReply: { taken_from: { from_day: "2022-01-01",
                                                          to_day: "2022-12-31" } } });
    failed.error = "the engine refused";
    expect(await lineOf(failed)).toBe("The server's helper: the engine refused");
    failed.remove();
  });

  it("the indexing counts ride beside the window's line", async () => {
    const el = document.createElement("digup-footer");
    el.results = results({ lastReply: { taken_from: { from_day: "2024-03-05",
                                                      to_day: "2024-03-05" } } });
    el.indexing = { state: "indexing", files_done: 12, files: 40, searchable: 9 };
    expect(await lineOf(el)).toBe(
      "Taken 2024-03-05 → 2024-03-05 · 1 result · indexing indexing 12/40 · searchable 9");
  });
});
