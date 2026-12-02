// search-controller.js — the keyword-first loop, verbatim from the desktop panel
// (words at once with the last word as a prefix, meaning after the 120 ms pause,
// embed_ahead warming the vector) and its generation guards. These are the rules
// the vanilla app.js had; the migration keeps them byte-for-byte in behavior.
import { describe, expect, it, beforeEach, afterEach, vi } from "vitest";
import { createStore } from "./store.js";
import { createSearchController } from "./search-controller.js";
import { installFetch, mockReply } from "../lib/test-util.js";
import { WEAKER } from "../lib/format.js";

const hit = (id, kind, z) => ({ media_id: id, kind, path: `/f/${id}.${kind === "image" ? "jpg" : "mp4"}`, z });
const filters = { kinds: [], limit: 40, code: false };

const initial = () => ({ phase: "empty", strong: [], weaker: [], groups: [],
  hitsById: new Map(), showWeaker: false, selection: null, lastReply: null });

describe("queryChanged — the keyword-first pair + embed_ahead", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("words NOW (prefix_last), the vector warmed, meaning after the pause", async () => {
    const store = createStore({ results: initial(), filters, isCode: false, text: "", navigated: false });
    const calls = installFetch({
      "POST /api/v1/search": mockReply(200, { hits: [hit("m1", "image", 3.1)], strong: 1, meaning: true, ms: {} }),
      "POST /api/v1/embed_ahead": mockReply(200, {}),
    });
    const api = async (path, options) => {
      const r = await globalThis.fetch(path, options);
      return r.json();
    };
    const c = createSearchController({ api, store });
    c.queryChanged("dog", filters);
    // The keyword call + the warm-up fire immediately; meaning waits for the pause.
    expect(calls.map((x) => x.path)).toEqual(["/api/v1/search", "/api/v1/embed_ahead"]);
    const body = JSON.parse(calls[0].options.body);
    expect(body).toMatchObject({ q: "dog", meaning: false, prefix_last: true, limit: 40 });
    expect(body.kinds).toBeNull();                       // all kinds = null (the engine's shape)
    await vi.advanceTimersByTimeAsync(120);
    await vi.waitFor(() => store.get().results.phase === "meaning");
    const meaningCall = calls[2];
    expect(JSON.parse(meaningCall.options.body)).toMatchObject({ q: "dog", meaning: true });
    expect(!("prefix_last" in JSON.parse(meaningCall.options.body))).toBe(true);
    expect(store.get().results.phase).toBe("meaning");
    expect(store.get().results.groups).toEqual([{ title: "Images", rows: [expect.objectContaining({ media_id: "m1" })] }]);
    expect(store.get().results.selection).toBe("m1");
  });

  it("empty text asks the engine nothing; code: prefix opens code mode", async () => {
    const store = createStore({ results: initial(), filters, isCode: false, text: "", navigated: false });
    const calls = installFetch({});
    const c = createSearchController({ api: async () => ({}), store });
    c.queryChanged("   ", filters);
    expect(calls.length).toBe(0);
    expect(store.get().results.phase).toBe("empty");
    c.queryChanged("code: rope", { ...filters, code: false });
    await Promise.resolve(); await Promise.resolve();
    expect(store.get().isCode).toBe(true);
    expect(store.get().text).toBe("rope");
    expect(store.get().results.phase).not.toBe("empty");   // searching: not the idle page
  });

  it("a late reply from an OLD keystroke never lands (generation guard)", async () => {
    const store = createStore({ results: initial(), filters, isCode: false, text: "", navigated: false });
    let resolveFirst;
    const first = new Promise((r) => { resolveFirst = r; });
    let n = 0;
    const api = async (path, options) => {
      n++;
      if (n === 1) return first;                                   // the "d" keyword reply, slow
      return { hits: [hit("m2", "image", 4)], strong: 1, meaning: true, ms: {} };
    };
    const c = createSearchController({ api, store });
    c.queryChanged("d", filters);
    c.queryChanged("do", filters);                                   // typing continues
    resolveFirst({ hits: [hit("m1", "image", 2)], strong: 1, meaning: false, ms: {} });
    await first; await Promise.resolve(); await Promise.resolve();
    expect(store.get().results.strong[0].media_id).toBe("m2");       // the late m1 was dropped
  });

  it("navigation walks the rows (strong, the weaker fold sentinel, the unfolded ones)", async () => {
    const store = createStore({ results: initial(), filters, isCode: false, text: "", navigated: false });
    const api = async () => ({ hits: [hit("a", "image", 3), hit("b", "image", 2.5), hit("c", "video", 2.2)],
                               strong: 2, meaning: true, ms: {} });
    const c = createSearchController({ api, store });
    c.queryChanged("x", filters);
    await vi.waitFor(() => store.get().results.phase === "meaning");
    expect(c.rowIDs()).toEqual(["a", "b", WEAKER]);
    c.move(1);
    expect(store.get().results.selection).toBe("b");
    c.move(1);
    expect(store.get().results.selection).toBe(WEAKER);
    c.toggleWeaker();
    expect(c.rowIDs()).toEqual(["a", "b", WEAKER, "c"]);
    c.toggleWeaker();                                              // folded: the sentinel leaves
    expect(c.rowIDs()).toEqual(["a", "b", WEAKER]);
  });
});

// (the tests wait on the store directly — vi.waitFor advances fake timers)

// A promise-shaped api for the plain tests (no fake-timer sequencing).
describe("search-controller — selection bookkeeping", () => {
  it("the first row is selected for a fresh reply; a navigated selection survives", async () => {
    const store = createStore({ results: initial(), filters, isCode: false, text: "", navigated: false });
    const c = createSearchController({ api: async () => ({
      hits: [hit("a", "image", 3), hit("b", "image", 2)], strong: 1, meaning: true, ms: {} }), store });
    c.queryChanged("x", filters);
    await vi.waitFor(() => store.get().results.selection);
    expect(store.get().results.selection).toBe("a");
    c.select("b");
    expect(store.get().results.selection).toBe("b");
    expect(store.get().navigated).toBe(true);
    expect(c.selectedHit().media_id).toBe("b");
  });
});

// #117 (2026-11-28): a standing-out video answers up to THREE moments — three hit rows
// sharing ONE path. The server mints a media_id per hit row, so the rows are distinct by
// construction; this pins that the UI machinery keeps them separate (ids, selection,
// the hitsById lookup) instead of collapsing on the shared path.
describe("search-controller — one video, three moments (#117)", () => {
  const moments = [
    { media_id: "m1", kind: "video", path: "/f/ride.mp4", segment: "frame", segment_id: 41, loc: 1.0 },
    { media_id: "m2", kind: "video", path: "/f/ride.mp4", segment: "frame", segment_id: 42, loc: 20.0 },
    { media_id: "m3", kind: "video", path: "/f/ride.mp4", segment: "frame", segment_id: 43, loc: 31.0 },
  ];

  it("the moments are three rows, walked and resolved one by one", async () => {
    const store = createStore({ results: initial(), filters, isCode: false, text: "", navigated: false });
    const c = createSearchController({ api: async () => ({ hits: moments, strong: 3, meaning: true, ms: {} }), store });
    c.queryChanged("ride", filters);
    await vi.waitFor(() => store.get().results.selection);
    expect(c.rowIDs()).toEqual(["m1", "m2", "m3"]);
    expect(store.get().results.groups[0].rows).toHaveLength(3);
    expect(store.get().results.selection).toBe("m1");
    c.move(1);
    expect(c.selectedHit().segment_id).toBe(42);
    c.select("m3");
    expect(c.selectedHit().loc).toBe(31.0);
    expect(store.get().results.hitsById.size).toBe(3, "one entry per moment, not one per file");
  });
});

// "name: …" — the engine's own prefix (Searcher parses it inside `search`, and SearchService
// skips the encoder for it), so the query carries it as TEXT. Issue #190's review round: the
// server's UI shows the box, and the controller composes the prefix exactly once.
describe("search-controller — the name: prefix rides the text", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  const setup = () => {
    const store = createStore({ results: initial(), filters, isCode: false, isNames: false,
                                text: "", navigated: false });
    const calls = installFetch({
      "POST /api/v1/search": mockReply(200, { hits: [hit("m1", "image", 3.1)], strong: 1, meaning: false, ms: {} }),
      "POST /api/v1/embed_ahead": mockReply(200, {}),
    });
    const api = async (path, options) => (await globalThis.fetch(path, options)).json();
    return { store, calls, c: createSearchController({ api, store }) };
  };

  it("a typed prefix passes through once — words, warm-up and meaning all carry it", async () => {
    const { store, calls, c } = setup();
    c.queryChanged("name: in", { ...filters, names: false });
    const words = JSON.parse(calls[0].options.body);
    expect(words).toMatchObject({ q: "name: in", code: false, prefix_last: true });
    expect(JSON.parse(calls[1].options.body).q).toBe("name: in");   // embed_ahead: the engine's own check sleeps the encoder
    expect(store.get().isNames).toBe(true);
    await vi.advanceTimersByTimeAsync(120);
    expect(JSON.parse(calls[2].options.body).q).toBe("name: in");
  });

  // (The names BOX composition test retired 2026-11-27: the toggle left the bar; the
  // typed prefix above is the engine's path and the ONLY one.)

  // The People search (round twelve, 2026-11-27, the user's pool law): a person id rides
  // the search body (both keyword-first calls); the ENGINE pools the search into her
  // photos — the UI relays. Code mode drops it: faces live on photos, never on code rows.
  it("the person filter rides the search body; code mode drops it", async () => {
    const { calls, c } = setup();
    c.queryChanged("dog", { ...filters, person: 3 });
    expect(JSON.parse(calls[0].options.body).person).toBe(3);
    await vi.advanceTimersByTimeAsync(120);
    expect(JSON.parse(calls[2].options.body).person).toBe(3);
    calls.length = 0;
    c.queryChanged("rope", { ...filters, code: true, person: 3 });
    expect(JSON.parse(calls[0].options.body).person).toBe(undefined);
  });

  // The Calendar window (round thirteen, 2026-12-01, METADATA.md §3–§4): the spelled dates ride
  // the verb on both keyword-first calls and the ENGINE pools the search into the files taken
  // inside the window (its z's are the window's; the answer carries `taken_from`). Code mode
  // drops them — code files carry no capture date. An unset edge is left out of the body
  // entirely, so every existing verb pin stays byte-identical.
  it("the calendar window rides the search body; code mode drops it", async () => {
    const { calls, c } = setup();
    c.queryChanged("dog", { ...filters, after: "2022-01-01", before: "2022-12-31" });
    expect(JSON.parse(calls[0].options.body))
      .toMatchObject({ after: "2022-01-01", before: "2022-12-31" });
    await vi.advanceTimersByTimeAsync(120);
    expect(JSON.parse(calls[2].options.body))
      .toMatchObject({ after: "2022-01-01", before: "2022-12-31" });

    calls.length = 0;
    c.queryChanged("dog", { ...filters, after: "2024-03-05" });
    const since = JSON.parse(calls[0].options.body);
    expect(since.after).toBe("2024-03-05");
    expect("before" in since).toBe(false);

    calls.length = 0;
    c.queryChanged("rope", { ...filters, code: true, after: "2022-01-01", before: "2022-12-31" });
    const codeBody = JSON.parse(calls[0].options.body);
    expect("after" in codeBody).toBe(false);
    expect("before" in codeBody).toBe(false);
  });

  // (The scope keeps test retired 2026-11-27: the scope/extension selects left the
  // search bar; the verb fields they rode stay on the API for CLI clients, pinned
  // server-side in test_api.py.)

  it("code wins a text carrying both prefixes: the code prefix is the flag, names is off", async () => {
    const { store, calls, c } = setup();
    c.queryChanged("code: name: in", { ...filters, names: true });
    expect(store.get().isCode).toBe(true);
    expect(store.get().isNames).toBe(false);
    expect(JSON.parse(calls[0].options.body)).toMatchObject({ q: "name: in", code: true });
  });
});

// `find like this` (#162/#121, 2026-11-25): the clicked photo rides the REST law as its
// MINTED handle — paths never cross the API, the server resolves the handle. The scope
// keeps ride the same fields as a text search (the server relays, the engine narrows),
// the People filter does NOT (find-like answers pictures), and the answer lands in the
// SAME groups machinery under the "findLike" phase — the generation law guards it like
// queryChanged's own.
describe("search-controller — findLike (the picture IS the query)", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  const setup = () => {
    const store = createStore({ results: initial(), filters, isCode: false, text: "", navigated: false });
    const calls = installFetch({
      "POST /api/v1/find-like": mockReply(200, { hits: [hit("m1", "image", 3.1)], strong: 1, meaning: true, ms: {} }),
    });
    const api = async (path, options) => (await globalThis.fetch(path, options)).json();
    return { store, calls, c: createSearchController({ api, store }) };
  };

  it("the handle rides /find-like; unset keeps drop, all-kinds answers null", async () => {
    const { store, calls, c } = setup();
    c.findLike("m7");
    expect(calls.map((x) => x.path)).toEqual(["/api/v1/find-like"]);
    const body = JSON.parse(calls[0].options.body);
    expect(body).toMatchObject({ media_id: "m7", limit: 40, kinds: null });
    expect("q" in body).toBe(false);          // the picture IS the query — no words ride
    expect("person" in body).toBe(false);     // the People filter does not ride
    expect("after" in body).toBe(false);      // neither does the Calendar window (round thirteen):
    expect("before" in body).toBe(false);     // find-like ranks the field, a pool is a text act
    expect("under" in body).toBe(false);      // unset keeps keep the verb minimal
    expect("ext" in body).toBe(false);
    await vi.advanceTimersByTimeAsync(0);     // the reply rides microtasks: flush them
    expect(store.get().results.phase).toBe("findLike");
    expect(store.get().results.strong[0].media_id).toBe("m1");
    expect(store.get().results.selection).toBe("m1");
  });

  it("the scope keeps and the ticked kinds ride the body; the person filter does not", async () => {
    const { calls, c } = setup();
    c.queryChanged("", { ...filters, kinds: ["image", "screenshot"],
                         under: ["/photos/vienna"], ext: ["jpg"], person: 3,
                         after: "2022-01-01", before: "2022-12-31" });
    expect(calls.length).toBe(0);             // empty text asks the engine nothing
    c.findLike("m7");
    const body = JSON.parse(calls[0].options.body);
    expect(body).toMatchObject({ media_id: "m7", kinds: ["image", "screenshot"],
                                 under: ["/photos/vienna"], ext: ["jpg"] });
    expect("person" in body).toBe(false);
    // The Calendar window never pools a reference search (round thirteen, both fronts state
    // the law): a set window is on the filters here and is not on the verb.
    expect("after" in body).toBe(false);
    expect("before" in body).toBe(false);
  });

  it("findLike silences the paused typing — no meaning call lands after it", async () => {
    const { calls, c } = setup();
    c.queryChanged("dog", filters);           // words + embed_ahead fire now, meaning at +120 ms
    c.findLike("m7");
    await vi.advanceTimersByTimeAsync(400);
    expect(calls.filter((x) => x.path === "/api/v1/search").length).toBe(1);
  });

  it("a late find-like answer never overrides newer typing (generation law)", async () => {
    const store = createStore({ results: initial(), filters, isCode: false, text: "", navigated: false });
    let resolveFind;
    const find = new Promise((r) => { resolveFind = r; });
    const api = async (path) =>
      path.endsWith("/find-like")
        ? find
        : { hits: [hit("m9", "image", 4)], strong: 1, meaning: true, ms: {} };
    const c = createSearchController({ api, store });
    c.findLike("m7");
    c.queryChanged("dog", filters);           // typing continues: the find-like answer is stale
    await vi.advanceTimersByTimeAsync(120);   // the fresh query's meaning lands
    resolveFind({ hits: [hit("m1", "image", 3.1)], strong: 1, meaning: true, ms: {} });
    await vi.advanceTimersByTimeAsync(1);     // flush the late answer's microtasks
    expect(store.get().results.strong[0].media_id).toBe("m9");
    expect(store.get().results.phase).toBe("meaning");
  });
});
