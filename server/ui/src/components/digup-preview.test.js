// digup-preview — the facts block's `Find like this` (#162/#121, 2026-11-25): the
// photo rides the REST law as its minted media handle (paths never cross the API);
// the shell listens for digup:find-like. Pictures only — the engine has no picture
// vector for a document/audio/video row, so facts blocks for those carry no dead
// button (lib/media.js factsTemplate, shared with the embed — preview and embed
// keep it byte-identical).
import { describe, expect, it, afterEach } from "vitest";
import "./digup-preview.js";
import { onceEvent } from "../lib/test-util.js";

const photo = { media_id: "p1", kind: "image", path: "/x/a.jpg", z: 3.2 };
const doc = { media_id: "d1", kind: "pdf", path: "/x/report.pdf", segment: 2 };
const clip = { media_id: "v1", kind: "video", path: "/x/c.mp4", loc: 12 };

async function mount(hit) {
  const el = document.createElement("digup-preview");
  el.hit = hit;
  document.body.append(el);
  await el.updateComplete;
  return el;
}

const findButton = (el) => [...el.shadowRoot.querySelectorAll(".facts button")]
  .find((b) => b.textContent.trim() === "Find like this");

describe("digup-preview — the facts Find-like button", () => {
  let el;
  afterEach(() => el?.remove());

  it("a photo's facts block carries the button; the click names the minted handle", async () => {
    el = await mount(photo);
    const button = findButton(el);
    expect(button).not.toBeNull();
    expect(button.title).toBe("Ask the engine for pictures like this one");
    const p = onceEvent(document, "digup:find-like");
    button.click();
    expect((await p).detail.mediaId).toBe("p1");
  });

  it("document and video facts carry no find button (no picture vector, no dead control)", async () => {
    el = await mount(doc);
    expect(findButton(el)).toBeUndefined();
    el.remove();
    el = await mount(clip);
    expect(findButton(el)).toBeUndefined();
  });

  it("Open and Download ride the minted media route (the path stays out of the API)", async () => {
    el = await mount(photo);
    const links = [...el.shadowRoot.querySelectorAll(".facts a")].map((a) => a.getAttribute("href"));
    expect(links.every((href) => href.includes("/api/v1/media/p1/file"))).toBe(true);
  });
});

// The copies surface (B0 UI round, 2026-12-07): a grouped hit (paths + the server's
// parallel path_ids) lists every path, marks the engine's representative "Best", and
// the picture/facts/Open follow the CURRENT copy — the user's law: the open button
// belongs to the image on screen.
const grouped = {
  media_id: "g1", kind: "image", path: "/x/a.jpg", z: 3.2,
  paths: ["/x/a.jpg", "/y/dup-a.jpg", "/z/again-a.jpg"],
  path_ids: ["g1", "g2", "g3"],
};

describe("digup-preview — the copies surface", () => {
  let el;
  afterEach(() => el?.remove());

  it("a grouped hit lists every path, the representative badged Best, one Open per path", async () => {
    el = await mount(grouped);
    const rows = [...el.shadowRoot.querySelectorAll(".copy-row")];
    expect(rows.length).toBe(3);
    expect(rows.map((r) => r.querySelector(".copy-path").textContent))
      .toEqual(["/x/a.jpg", "/y/dup-a.jpg", "/z/again-a.jpg"]);
    expect(rows[0].querySelector(".badge.best").textContent).toBe("Best");
    expect(rows[1].querySelector(".badge.best")).toBeNull();
    expect(el.shadowRoot.querySelector(".copies-title").textContent)
      .toContain("2 copies");
    const opens = [...el.shadowRoot.querySelectorAll(".copy-row a")].map((a) => a.getAttribute("href"));
    expect(opens).toEqual(["/api/v1/media/g1/file", "/api/v1/media/g2/file", "/api/v1/media/g3/file"]);
  });

  it("picking a copy makes it current: the facts Open/Download follow its handle", async () => {
    el = await mount(grouped);
    const rows = [...el.shadowRoot.querySelectorAll(".copy-row")];
    rows[2].querySelector(".copy-pick").click();
    await el.updateComplete;
    expect(rows[2].classList.contains("current")).toBe(true);
    expect(rows[2].querySelector(".copy-pick").getAttribute("aria-pressed")).toBe("true");
    expect(rows[0].querySelector(".copy-pick").getAttribute("aria-pressed")).toBe("false");
    // The facts block now describes the current copy and its Open rides its handle.
    expect(el.shadowRoot.querySelector(".facts .title").textContent).toBe("again-a.jpg");
    const links = [...el.shadowRoot.querySelectorAll(".facts a")].map((a) => a.getAttribute("href"));
    expect(links.every((href) => href.includes("/api/v1/media/g3/file"))).toBe(true);
  });

  it("a selection change resets to the representative (the engine's own path first)", async () => {
    el = await mount(grouped);
    el.shadowRoot.querySelectorAll(".copy-row")[1].querySelector(".copy-pick").click();
    await el.updateComplete;
    el.hit = { ...grouped, media_id: "h1", path: "/x/a.jpg" };
    await el.updateComplete;
    expect(el.shadowRoot.querySelector(".copy-row.current .copy-path").textContent).toBe("/x/a.jpg");
    expect(el.shadowRoot.querySelector(".facts a").getAttribute("href")).toContain("/api/v1/media/h1/file");
  });

  it("an ungrouped hit — or a mismatched path_ids — renders no copies block (pre-B0 shape)", async () => {
    el = await mount(photo);
    expect(el.shadowRoot.querySelector(".copies")).toBeNull();
    el.remove();
    el = await mount({ ...grouped, path_ids: ["g1", "g2"] });   // desynced: never render
    expect(el.shadowRoot.querySelector(".copies")).toBeNull();
  });
});
