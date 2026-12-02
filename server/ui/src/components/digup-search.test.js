// digup-search — the ONE search route: every control change emits `digup:query-change`
// with the full filter set (the search-controller runs it; nothing here fetches).
// The in-field keys mirror the desktop panel: ↑↓ pick, ↩ open, Space preview after
// navigation, code prefix and checkbox one state.
import { describe, expect, it, beforeEach, afterEach, vi } from "vitest";
import "./digup-search.js";
import { onceEvent } from "../lib/test-util.js";

const key = (target, k) => target.dispatchEvent(
  new KeyboardEvent("keydown", { key: k, bubbles: true, composed: true, cancelable: true }));

async function mount() {
  const el = document.createElement("digup-search");
  document.body.append(el);
  await el.updateComplete;
  return el;
}

describe("digup-search", () => {
  let el;
  beforeEach(async () => { el = await mount(); });
  afterEach(() => el.remove());

  it("typing emits the full filter set with all six kinds by default", async () => {
    const p = onceEvent(document, "digup:query-change");
    const q = el.shadowRoot.getElementById("q");
    q.value = "dog";
    q.dispatchEvent(new Event("input"));
    const detail = (await p).detail;
    expect(detail.text).toBe("dog");
    expect(detail.limit).toBe(40);
    expect(detail.code).toBe(false);
    expect(detail.kinds).toEqual(["screenshot", "image", "pdf", "doc", "video", "audio"]);
  });

  it("the code checkbox and a kind un-tick ride the same event", async () => {
    const p = onceEvent(document, "digup:query-change");
    const code = el.shadowRoot.getElementById("code");
    code.checked = true;
    code.dispatchEvent(new Event("change"));
    const detail = (await p).detail;
    expect(detail.code).toBe(true);

    const p2 = onceEvent(document, "digup:query-change");
    const shot = el.shadowRoot.querySelector("#find .kind[data-kind=screenshot] input");
    shot.checked = false;
    shot.dispatchEvent(new Event("change"));
    expect((await p2).detail.kinds).toEqual(["image", "pdf", "doc", "video", "audio"]);
  });

  it("the limit select changes the asked-for count", async () => {
    const p = onceEvent(document, "digup:query-change");
    const limit = el.shadowRoot.getElementById("limit");
    limit.value = "100";
    limit.dispatchEvent(new Event("change"));
    expect((await p).detail.limit).toBe(100);
  });

  // The search-bar law (2026-11-27, the user): the names toggle and the scope/extension
  // selects are OFF the bar — the only extra control right of the kind chips is the
  // People dropdown. The typed prefixes stay in the field ("code: …", "name: …").
  it("the bar carries no names box and no scope selects (the 2026-11-27 law)", async () => {
    expect(el.shadowRoot.getElementById("names")).toBe(null);
    expect(el.shadowRoot.getElementById("scope")).toBe(null);
    expect(el.shadowRoot.getElementById("ext")).toBe(null);
    expect(el.shadowRoot.getElementById("q").placeholder).toContain("name: …");
    const code = el.shadowRoot.getElementById("code");
    expect(code).not.toBeNull();
    const p = onceEvent(document, "digup:query-change");
    code.checked = true;
    code.dispatchEvent(new Event("change"));
    const d = (await p).detail;
    expect(d.code).toBe(true);
    expect("names" in d).toBe(false);
    expect("under" in d).toBe(false);
    expect("ext" in d).toBe(false);
  });

  it("the all button is a toggle: all six on → click clears all → click restores all", async () => {
    const all = el.shadowRoot.getElementById("kinds-all");
    expect(all.getAttribute("aria-pressed")).toBe("true");            // the default: all on
    const p1 = onceEvent(document, "digup:query-change");
    all.click();
    expect((await p1).detail.kinds).toEqual([]);                      // all cleared
    expect(all.getAttribute("aria-pressed")).toBe("false");
    expect([...el.shadowRoot.querySelectorAll("#find .kind input")].every((i) => !i.checked)).toBe(true);
    const p2 = onceEvent(document, "digup:query-change");
    all.click();
    expect((await p2).detail.kinds).toEqual(["screenshot", "image", "pdf", "doc", "video", "audio"]);
    expect(all.getAttribute("aria-pressed")).toBe("true");
    expect([...el.shadowRoot.querySelectorAll("#find .kind input")].every((i) => i.checked)).toBe(true);
  });

  it("suggestion chips take this route: setValue writes the field and emits", async () => {
    const p = onceEvent(document, "digup:query-change");
    el.setValue("a campfire");
    const detail = (await p).detail;
    expect(detail.text).toBe("a campfire");
    expect(el.shadowRoot.getElementById("q").value).toBe("a campfire");
  });

  // The People dropdown (round twelve, 2026-11-27, the user's pool law): the ONE control
  // right of the kind chips, listing the store's named people; a pick rides the SAME
  // search event with `person`, and the ENGINE pools the search into that person's
  // photos (z computed in the pool). No names (no consent, no names yet) → no dropdown.
  // Code mode hides it: faces live on photos, not on code rows.
  it("the People dropdown: named people right of the chips, a pick emits person", async () => {
    expect(el.shadowRoot.getElementById("people-filter")).toBe(null);   // no names: hidden
    el.names = [{ id: 3, name: "Angela", count: 12 }, { id: 7, name: "Zora", count: 4 }];
    await el.updateComplete;
    const box = el.shadowRoot.getElementById("people-filter");
    expect(box).not.toBe(null);
    const options = [...box.querySelectorAll("option")].map((o) => o.textContent);
    expect(options[0]).toBe("People: everyone");
    expect(options[1]).toBe("Angela (12)");
    const p = onceEvent(document, "digup:query-change");
    box.value = "3";
    box.dispatchEvent(new Event("change"));
    expect((await p).detail.person).toBe(3);
    // Back to everyone: the filter goes away on the same route.
    const p2 = onceEvent(document, "digup:query-change");
    box.value = "";
    box.dispatchEvent(new Event("change"));
    expect((await p2).detail.person).toBe(null);
  });

  it("the People dropdown hides in code mode", async () => {
    el.names = [{ id: 3, name: "Angela", count: 12 }];
    el.isCode = true;
    await el.updateComplete;
    await el.updateComplete;
    expect(el.shadowRoot.getElementById("people-filter")).toBe(null);
  });

  // The Calendar window (round thirteen, 2026-12-01, METADATA.md §3–§4): the two edges ride
  // NATIVE date inputs (`<input type=date>` — the native-control rule) right of the People
  // dropdown, and the search re-runs POOLED: the engine pools the files taken inside the window
  // and computes its z's inside that pool. The UI sends the dates exactly as spelled and relays
  // `taken_from`; the engine owns the edges and answers 422 for a day its calendar cannot name.
  it("the Calendar dates ride the same search event, an unset edge emits null", async () => {
    const after = el.shadowRoot.getElementById("taken-after");
    const before = el.shadowRoot.getElementById("taken-before");
    expect(after.type).toBe("date");
    expect(before.type).toBe("date");
    expect(el.shadowRoot.getElementById("taken-clear")).toBe(null);   // no window, no clear act

    const p = onceEvent(document, "digup:query-change");
    after.value = "2022-01-01";
    after.dispatchEvent(new Event("change"));
    const detail = (await p).detail;
    expect(detail.after).toBe("2022-01-01");
    expect(detail.before).toBe(null);                       // a "since" search

    const p2 = onceEvent(document, "digup:query-change");
    before.value = "2022-12-31";
    before.dispatchEvent(new Event("change"));
    expect((await p2).detail).toMatchObject({ after: "2022-01-01", before: "2022-12-31" });

    // "any time" clears both edges on the same route, and the fields show it.
    await el.updateComplete;
    const clear = el.shadowRoot.getElementById("taken-clear");
    expect(clear).not.toBe(null);
    const p3 = onceEvent(document, "digup:query-change");
    clear.click();
    const cleared = (await p3).detail;
    expect(cleared.after).toBe(null);
    expect(cleared.before).toBe(null);
    await el.updateComplete;
    expect(el.shadowRoot.getElementById("taken-after").value).toBe("");
    expect(el.shadowRoot.getElementById("taken-clear")).toBe(null);
  });

  it("the Calendar control hides in code mode (code files carry no capture date)", async () => {
    el.isCode = true;
    await el.updateComplete;
    await el.updateComplete;
    expect(el.shadowRoot.getElementById("calendar-filter")).toBe(null);
  });

  // (The scope-select tests retired 2026-11-27 with the controls themselves — the
  // "no names box and no scope selects" pin above is the bar's law now.)

  it("in-field keys: ↑↓ nav, ↩ activate, Space previews only after navigation", async () => {
    const nav = onceEvent(document, "digup:nav");
    key(el.shadowRoot.getElementById("q"), "ArrowDown");
    expect((await nav).detail.step).toBe(1);

    const act = onceEvent(document, "digup:activate");
    key(el.shadowRoot.getElementById("q"), "Enter");
    await act;

    // Space BEFORE navigation types a space (no preview event).
    el.navigated = false;
    el.hasSelection = true;
    await el.updateComplete;
    let previewed = false;
    document.addEventListener("digup:preview", () => { previewed = true; }, { once: true, capture: true });
    key(el.shadowRoot.getElementById("q"), " ");
    await el.updateComplete;
    expect(previewed).toBe(false);

    el.navigated = true;
    await el.updateComplete;
    const preview = onceEvent(document, "digup:preview");
    key(el.shadowRoot.getElementById("q"), " ");
    await preview;
  });
});
