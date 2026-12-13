// DigUp's window on Windows and Linux (tried out on the Mac first), for the searches the panel is too small for: kind
// filters with what the query found of each kind, the results as a grid of pictures (code as a list), the selected
// one in a preview pane with why it matched, and a status bar with indexing. Before a search it shows the home:
// examples to try, what's indexed, the shortcut. The Mac app's search window (Sources/DigUpApp/SearchWindow.swift) is
// the reference; the helper (`digup search-service`) does the work, and results.js has what a result says.
"use strict";

const TYPING_PAUSE = 120;   // ms after the last keystroke until the search runs (the query was embedded meanwhile)
const LIMIT = 120;
const FILTERS = [
  { key: "screenshots", title: "Screenshots", kinds: ["screenshot"], icon: "screenshot" },
  { key: "images", title: "Images", kinds: ["image"], icon: "image" },
  { key: "documents", title: "Documents", kinds: ["pdf", "doc"], icon: "doc" },
  { key: "video", title: "Video", kinds: ["video"], icon: "video" },
  { key: "audio", title: "Audio", kinds: ["audio"], icon: "audio" },
];
const FILTER_OF_KIND = { screenshot: "screenshots", image: "images", pdf: "documents", doc: "documents", video: "video",
                         audio: "audio" };
const EXAMPLES = [
  ["a screenshot of an error message", "screenshots"], ["receipt", "documents"], ["whiteboard notes", "images"],
  ["someone laughing", "audio"], ["a dog on the beach", "video"], ["slides about the budget", "documents"],
];
/// What the home counts, in this order: "136 screenshots, 104 images, 25 PDFs…"
const KIND_ORDER = ["screenshot", "image", "pdf", "doc", "audio", "video", "code"];
const COUNTED = { screenshot: ["screenshot", "screenshots"], image: ["image", "images"], pdf: ["PDF", "PDFs"],
                  doc: ["document", "documents"], audio: ["audio file", "audio files"], video: ["video", "videos"],
                  code: ["code file", "code files"] };

const $ = (id) => document.getElementById(id);
const $query = $("query"), $content = $("content"), $side = $("side"), $kinds = $("kinds"), $menu = $("menu");

const state = {
  query: "",
  filter: null,         // a FILTERS key, "code", or null for everything
  person: null,         // the People search (round twelve, 2026-11-27): a person id, null =
                        // everyone — the engine POOLS the search into that person's photos
  taken: null,          // the Calendar search (round thirteen, 2026-12-01): {from, to} spelled as
                        // dates ("YYYY-MM-DD", either side optional), null = any time — the engine
                        // POOLS the search into the files taken inside the window (METADATA.md §3)
  people: [],           // the store's NAMED people (the dropdown's list; empty = no consent, hidden)
  text: "",             // what was searched (without "code:")
  ranked: [],           // the strong results, best first
  weaker: [],           // below half the best one's score: folded
  counts: {},           // strong results of each filter for the query, whatever the filter (the chips' numbers)
  meaning: true,        // the results matched by meaning too (false: words only)
  hasResults: false,    // the results of the query in the field are in
  codePhase: null,      // "hint": "code:" alone; "off": no code folders
  selection: null,      // a result row's key (rowKey below), or null
  showWeaker: false,
  showsPreview: true,
  navigated: false,     // the selection was moved by the arrow keys or a click since the last edit: ← → move it then
  generation: 0,
  timer: null,
  composing: false,
  error: null,
  findFrom: null,       // the last answer is a "find like this" (#162/#121): {path, kind} of the reference
  takenFrom: null,      // the Calendar window the last answer ran on, verbatim from the engine
                        // ({from, to, from_day, to_day}): the z's are that window's, not the field's
  warning: null,        // the engine's own warning on the last answer, relayed verbatim
  info: { folders: [], hotkey: null, hasCode: false },
  app: {},              // indexing and the model, from the shell (status.rs): line, progress, caveat, counts
  indexed: null,        // files indexed of each kind (the home)
};
let debugPending = false;

// MARK: Searching

function isCode() {
  return state.filter === "code" || /^code:/i.test(state.query.trim());
}

/// The query or the filter changed: after a short pause in typing, the search (and the same search of one kind, for a
/// filter), all at once. The query's meaning is embedded on every keystroke, so the pause is the whole wait.
function run() {
  if (state.composing) return;
  const generation = ++state.generation;
  clearTimeout(state.timer);
  state.navigated = false;
  state.error = null;
  state.findFrom = null;   // the query answers a query — the find-like marker is the last answer's
  state.takenFrom = null;
  state.warning = null;
  const typed = state.query.trim();
  const code = isCode();
  const text = /^code:/i.test(typed) ? typed.slice(5).trim() : typed;
  state.codePhase = null;
  if (!typed || (code && (!state.info.hasCode || !text))) {
    Object.assign(state, { ranked: [], weaker: [], counts: {}, hasResults: false, selection: null });
    if (typed) state.codePhase = state.info.hasCode ? "hint" : "off";
    render();
    return;
  }
  ask({ op: "embed_ahead", q: text, code }).catch(() => {});
  // Results of an earlier query stay until these are in; with none to show, a spinner.
  renderBar();
  if (!state.hasResults) renderContent();
  const filter = FILTERS.find((item) => item.key === state.filter);
  // The People search (round twelve, 2026-11-27, the user's pool law): the person's id
  // rides the verb's `person` field, and the ENGINE pools the search — candidates are
  // that person's photos, z computed inside that pool, the store's membership its own
  // consent-gated read. The UI invents no filter; a closed store (no consent) leaves
  // the dropdown out and the field out (plain search, byte-parity).
  const scope = { person: code ? undefined : (state.person || undefined), ...takenFields(code) };
  state.timer = setTimeout(async () => {
    try {
      const all = await ask({ op: "search", q: text, code, meaning: true, limit: LIMIT, ...scope });
      const shown = filter && !code
        ? await ask({ op: "search", q: text, code, meaning: true, limit: LIMIT, ...scope,
                      kinds: filter.kinds }) : all;
      if (generation !== state.generation) return;
      const counts = {};
      if (code) counts.code = all.strong;
      else for (const hit of all.hits.slice(0, all.strong)) {
        const key = FILTER_OF_KIND[hit.kind];
        counts[key] = (counts[key] || 0) + 1;
      }
      const ranked = shown.hits.slice(0, shown.strong);
      const weaker = shown.hits.slice(shown.strong);
      Object.assign(state, { counts, text, meaning: shown.meaning, hasResults: true, showWeaker: false,
                             ranked, weaker, takenFrom: shown.taken_from ?? null });
      if (!rows().some((hit) => rowKey(hit) === state.selection)) state.selection = rowKey(rows()[0] ?? {}) ?? null;
      render();
      if (debugPending) report();
    } catch (error) {
      if (generation !== state.generation) return;
      state.error = String(error);
      renderStatus();
    }
  }, TYPING_PAUSE);
}

function setQuery(text) {
  $query.value = text;
  queryChanged();
}

function queryChanged(event) {
  if (state.composing || event?.isComposing) return;
  // compositionend already submitted this value; ignore its trailing input event.
  if (event?.type === "input" && $query.value === state.query) return;
  closeBig();
  state.query = $query.value;
  $("clear").hidden = !state.query;
  run();
}

function setFilter(key) {
  if (key === state.filter) return;
  state.filter = key;
  if (key !== "code") leaveCodeField();          // leaving code for files: "code:" goes from the field
  run();
}

/// "code:" leaves the field when a control leaves code mode (setFilter's law, shared
/// with the Names chip 2026-11-25: the field text is what the human typed, minus prefix).
function leaveCodeField() {
  const typed = state.query.trim();
  if (/^code:/i.test(typed)) {
    $query.value = typed.slice(5).trim();
    state.query = $query.value;
  }
}

/// The People dropdown's act (round twelve, 2026-11-27, the user's pool law): the same
/// query re-runs POOLED — the verb's `person` field makes the face store's photos the
/// candidate set, and the engine's z is computed inside that pool. The query vector is
/// identical, nothing is re-scored by the UI, and the crowded-out frames answer.
function setPerson(id) {
  if (state.person === id) return;
  state.person = id;
  run();
}

/// The Calendar search (round thirteen, 2026-12-01, `docs/implementation/METADATA.md` §3): the
/// window's fields as the verb takes them — the spelled dates, an unset side left out entirely (a
/// "since" / "until" search; an empty string would be a date the engine cannot name). Both edges
/// are inclusive, and the POOL law is the engine's: only the files taken inside the window are
/// candidates, and the z's are computed inside that pool. The UI sends the words the human picked
/// and relays the engine's answer; `taken_from` on the reply says the window ran.
function takenFields(code) {
  if (code || !state.taken) return {};
  const fields = {};
  if (state.taken.from) fields.after = state.taken.from;
  if (state.taken.to) fields.before = state.taken.to;
  return fields;
}

function setTaken(window) {
  const same = (state.taken ?? null) === (window ?? null)
    || (state.taken?.from === window?.from && state.taken?.to === window?.to);
  if (same) return;
  state.taken = window ?? null;
  run();
}

/// The chip's label: the window in the fewest words that still say both edges.
function takenLabel(window) {
  if (!window || (!window.from && !window.to)) return "Calendar: any time";
  const day = (text) => (text || "").replace(/^0+(\d)/, "$1").replace(/-/g, ".");
  if (window.from && window.to) return `${day(window.from)} → ${day(window.to)}`;
  return window.from ? `from ${day(window.from)}` : `until ${day(window.to)}`;
}

/// The panel's quick ranges, computed from the machine's own clock (the engine reads a date
/// window in the same zone it stamped the files in, so a local day is a local day on both sides).
function takenPresets() {
  const now = new Date();
  const day = (date) => `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
  const yearStart = new Date(now.getFullYear(), 0, 1);
  const lastYearStart = new Date(now.getFullYear() - 1, 0, 1);
  const lastYearEnd = new Date(now.getFullYear() - 1, 11, 31);
  const monthAgo = new Date(now.getFullYear(), now.getMonth() - 1, now.getDate());
  const yearAgo = new Date(now.getFullYear() - 1, now.getMonth(), now.getDate());
  return [
    { label: "Today", from: day(now), to: day(now) },
    { label: "Last 30 days", from: day(monthAgo), to: day(now) },
    { label: "This year", from: day(yearStart), to: day(now) },
    { label: "Last year", from: day(lastYearStart), to: day(lastYearEnd) },
    { label: "Past year", from: day(yearAgo), to: day(now) },
  ];
}

/// The Calendar panel: two dates and the two acts. It is a panel of the chip, anchored under it
/// by the shared law (the People dropdown's shape), inside #content, closed by every exit.
function openCalendarMenu(button) {
  const menu = element("div", "dropdown-menu calendar-menu");
  const pick = (value, placeholder) => {
    const input = element("input", "calendar-date");
    input.type = "date";
    input.value = value ?? "";
    input.placeholder = placeholder;
    input.setAttribute("aria-label", placeholder);
    return input;
  };
  const from = pick(state.taken?.from, "Taken on or after");
  const to = pick(state.taken?.to, "Taken on or before");
  const edges = element("div", "calendar-edges");
  edges.append(from, element("span", "calendar-arrow", "→"), to);
  menu.append(element("div", "dropdown-title", "Taken between"), edges);

  const apply = () => setTaken({ from: from.value || null, to: to.value || null });
  const chips = element("div", "calendar-presets");
  for (const preset of takenPresets()) {
    const chip = element("button", "calendar-preset", preset.label);
    chip.onclick = () => {
      from.value = preset.from;
      to.value = preset.to;
      closeAnchored();
      setTaken({ from: preset.from, to: preset.to });
    };
    chips.append(chip);
  }
  menu.append(chips);

  const acts = element("div", "calendar-acts");
  const ok = element("button", "calendar-act apply", "Apply");
  ok.onclick = () => { closeAnchored(); apply(); };
  const clear = element("button", "calendar-act clear", "Any time");
  clear.onclick = () => { closeAnchored(); setTaken(null); };
  acts.append(ok, clear);
  menu.append(acts);
  // Enter in either field is Apply; Escape is the shared panel exit.
  menu.onkeydown = (event) => {
    if (event.key === "Enter") { closeAnchored(); apply(); }
  };
  openAnchored(button, menu);
}

/// The dropdown's list: the named people only (`?named` law) — names the human has given are
/// the filter options. No consent (or no named people yet) → the list is empty → the dropdown
/// is not rendered. Reloaded on focus so names named in the panel show up without a restart.
async function loadPeople() {
  try {
    const reply = await invoke("faces_persons", { named: true });
    state.people = (reply.persons || []).filter((person) => person.name)
      .map((person) => ({ id: person.id, name: person.name, count: person.count }));
  } catch (error) {
    state.people = [];
  }
  renderBar();
}

/* The dropdown chip's OWN panel (the native-select cure, 2026-11-24; the shared law
   since 2026-11-25, the Scope panel retired 2026-11-27 with the search-bar cleanup):
   one panel on the page, anchored under the chip by
   its real rectangle, closed by every exit: a pick, an outside click, Escape, a page
   scroll, a re-render. */
let anchored = null;   // { button, menu, dismiss }

function closeAnchored() {
  if (!anchored) return;
  anchored.menu.remove();
  if (anchored.dismiss) document.removeEventListener("click", anchored.dismiss, true);
  anchored = null;
  flushThumbs();   // the decodes queued behind the panel land once it is gone
}

function openAnchored(button, menu) {
  closeAnchored();
  // LAW 2026-11-24/25: the panel lives INSIDE #content (the photos' paint layer — a fixed
  // panel paints on the root layer under this app's webview pins, z-index ignored).
  ($content ?? document.body).append(menu);
  // Absolute coords in #content layout space (its containing block): the button's viewport
  // rect converted, riding the content's scroll.
  const at = button.getBoundingClientRect();
  const box = $content.getBoundingClientRect();
  const width = Math.max(at.width, 210);
  menu.style.left = `${Math.max(4, Math.min($content.clientWidth - width - 4, at.left - box.left))}px`;
  menu.style.top = `${at.bottom - box.top + $content.scrollTop + 6}px`;
  anchored = { button, menu };
  // Dismiss (capture fires BEFORE the pill's own toggle): it must ignore clicks on the
  // panel (scrollbar/rows) and on the pill — dismissing there makes the pill's toggle
  // see a closed panel and REOPEN it (measured 2026-11-25: "a second click does not close").
  anchored.dismiss = (event) => {
    if (menu.contains(event.target) || button.contains(event.target)) return;
    closeAnchored();
  };
  setTimeout(() => document.addEventListener("click", anchored.dismiss, true), 0);
}

function openPeopleMenu(button) {
  const menu = element("div", "dropdown-menu");
  menu.setAttribute("role", "listbox");
  const rows = [{ id: null, label: "People: everyone" }].concat(
    state.people.map((p) => ({ id: p.id, label: `${p.name} (${p.count.toLocaleString()})` })));
  for (const row of rows) {
    const selected = row.id === null ? !state.person : row.id === state.person;
    const item = element("button", "dropdown-row" + (selected ? " selected" : ""), row.label);
    item.setAttribute("role", "option");
    item.setAttribute("aria-selected", String(selected));
    item.onclick = () => { closeAnchored(); setPerson(row.id); };
    menu.append(item);
  }
  openAnchored(button, menu);
}

/// Every result shown, in order: the strong ones, then the weaker ones once they're unfolded.
function rows() {
  return [...state.ranked, ...(state.showWeaker ? state.weaker : [])];
}

/// A result row's identity: the file, plus the segment and moment it points at when the
/// answer names one (#117: a video answers up to three moments — same path, three rows;
/// keyed on the path alone they collapse to one row and the arrows land on the first).
function rowKey(hit) {
  return hit.segment_id == null ? hit.path
       : hit.loc == null ? `${hit.path}#${hit.segment_id}`
       : `${hit.path}#${hit.segment_id}@${hit.loc}`;
}

function selectedHit() {
  const shown = rows();
  return shown.find((hit) => rowKey(hit) === state.selection) ?? shown[0] ?? null;
}

// The copies surface in the preview pane (the panel's B0 surface, ported 2026-12-12 — the
// user's ask: the window showed the "+N copies" badge but no paths): a hit whose content has
// more than one copy lists every path under the facts, and the CURRENT copy is what the
// picture, the facts and the actions act on. The pick is DERIVED per render (a selection
// whose rowKey doesn't match always shows the representative), so no stale state survives a
// selection change.
let sideCopyPick = { key: null, index: 0 };

function groupedCopies(hit) {
  return hit && hit.paths && hit.paths.length > 1 ? hit : null;
}

function sideHit(hit) {
  const copies = groupedCopies(hit);
  if (!copies || sideCopyPick.key !== rowKey(hit) || sideCopyPick.index === 0) return hit;
  return { ...hit, path: hit.paths[sideCopyPick.index] };
}

// MARK: Drawing

function render() {
  renderBar();
  renderContent();
  renderSide();
  renderStatus();
}

function renderBar() {
  closeAnchored();   // a re-render replaces the chips: the anchored panel goes with them
  const code = isCode();
  $("glass").classList.toggle("code", code);   // the glyph is CSS masks now (see window.css .glass)
  $query.placeholder = state.filter === "code" ? "Describe the code: “retry a request with backoff”, a name in it…"
    : state.info.hasCode ? "Describe it: “zebra in a video”, “code: retry with backoff”…"
    : "Describe it: “receipt from the hardware store”, “zebra in a video”…";
  $kinds.replaceChildren();
  $kinds.append(chip("All", null, null, state.filter === null && !code, () => setFilter(null), 1));
  FILTERS.forEach((filter, index) => {
    const selected = state.filter === filter.key && !code;
    $kinds.append(chip(filter.title, filter.icon, code ? null : state.counts[filter.key], selected,
                       () => setFilter(selected ? null : filter.key), index + 2));
  });
  // Round twelve (2026-11-27, the user's search-bar law): the ONLY extra control is
  // the People dropdown, RIGHT OF THE KIND CHIPS (right of Audio). The Names chip
  // (#66) and the Anywhere scope panel (#206/#132/#188) are retired from the bar —
  // the typed prefixes stay ("name: …" in the field), the dropdowns left nothing
  // useful on the bar. The People dropdown lists the store's named people; picking
  // one POOLS this search into their photos (the verb's `person`, the engine's
  // in-pool z); no consent → loadPeople found nothing → the control is not rendered.
  // The measured law (2026-11-24, the user's live check): the native <select> popup is a
  // dead seam in this app's webview — WebKitGTK's combo popup does not open in this
  // app's webview on this box (measured under the pins-era config; the rendering config
  // changed 2026-11-25 — the law is re-proven each UI round on the live app, not re-derived
  // from the pins). So the app's
  // dropdown is its OWN: a chip-shaped button + a fixed-position panel, the same act,
  // webview-independent. (The web UI keeps the native select — real browsers open those.)
  if (state.people.length && !code) {
    $kinds.append(element("span", "divider"));
    const picked = state.person && state.people.find((p) => p.id === state.person);
    const box = element("button", "chip dropdown-chip" + (picked ? " selected" : ""));
    box.append(element("span", "", picked ? picked.name : "People: everyone"),
               element("span", "dropdown-caret", "▾"));
    box.title = "Search this person's photos (the search re-runs among their photos only)";
    box.setAttribute("aria-label", "Search by person");
    box.setAttribute("aria-haspopup", "listbox");
    box.setAttribute("aria-expanded", String(anchored?.button === box));
    box.onclick = () => (anchored?.button === box ? closeAnchored() : openPeopleMenu(box));
    $kinds.append(box);
  }
  // The Calendar control (round thirteen, 2026-12-01, the user's Calendar filter): RIGHT OF THE
  // PEOPLE DROPDOWN, the same anchored-panel law. It is a POOL, not a filter on the answer: the
  // engine pools the search into the files taken inside the window and computes the z's inside it,
  // and every hit says where its date came from (`info.taken_from`). No consent and no model
  // setting is involved, so the chip is always on the files side; code files have no capture date,
  // so it leaves the bar with the code filter.
  if (!code) {
    $kinds.append(element("span", "divider"));
    const active = state.taken && (state.taken.from || state.taken.to);
    const box = element("button", "chip dropdown-chip calendar-chip" + (active ? " selected" : ""));
    box.append(element("span", "", takenLabel(state.taken)), element("span", "dropdown-caret", "▾"));
    box.title = "Search files taken between these days (the search re-runs inside the window, "
      + "and every hit says where its date came from)";
    box.setAttribute("aria-label", "Search by the day a file was taken");
    box.setAttribute("aria-haspopup", "dialog");
    box.setAttribute("aria-expanded", String(anchored?.button === box));
    box.onclick = () => (anchored?.button === box ? closeAnchored() : openCalendarMenu(box));
    $kinds.append(box);
  }
  if (state.info.hasCode) {
    $kinds.append(element("span", "divider"));
    $kinds.append(chip("Code", "code", code ? state.counts.code : null, code,
                       () => setFilter(state.filter === "code" ? null : "code"), 7));
  }
}

/// All · Screenshots 4 · Images 9 · …: what the query found of each kind; a click shows only that kind.
function chip(title, icon, count, selected, action, number) {
  const button = element("button", "chip" + (selected ? " selected" : ""));
  if (icon) button.insertAdjacentHTML("beforeend", ICONS[icon]);
  button.append(title);
  if (count != null && state.query.trim()) button.append(element("span", "number", count.toLocaleString()));
  button.title = `${title} (${MOD}${number})`;
  button.setAttribute("aria-pressed", String(selected));
  button.onclick = action;
  return button;
}

function renderContent() {
  closeAnchored();   // the menu lives inside #content now: this rebuild wipes it — drop the handle too
  pendingThumbs.length = 0;   // its cells are gone: the queued decodes paint nothing
  thumbnails.disconnect();
  $content.replaceChildren();
  $content.scrollTop = 0;
  if (!state.info.folders.length) $content.append(chooseFolders());
  else if (!state.query.trim()) $content.append(home());
  else if (state.codePhase) $content.append(codeHintOrOff());
  else if (!state.hasResults) $content.append(centered(element("div", "spinner")));
  else if (!state.ranked.length && !state.weaker.length) $content.append(nothingFound());
  else if (isCode()) $content.append(codeList());
  else $content.append(grid());
}

function grid() {
  const box = element("div");
  box.append(cells(state.ranked, "grid"));
  if (state.weaker.length) {
    box.append(weakerToggle());
    if (state.showWeaker) box.append(cells(state.weaker, "grid weaker-results"));
  }
  return box;
}

function cells(hits, className) {
  const box = element("div", className);
  for (const hit of hits) box.append(cell(hit));
  return box;
}

/// A result in the grid: its picture in a fixed box (a picture's own shape never sizes the cell), what kind it is,
/// the page or moment that matched, its name and folder.
function cell(hit) {
  const item = element("div", "cell" + (rowKey(hit) === state.selection ? " selected" : ""));
  item.dataset.path = hit.path;   // the file the render and the drag-out use
  item.dataset.key = rowKey(hit);      // the row the selection marks (#117: one file, several moments)
  item.setAttribute("role", "option");
  item.setAttribute("aria-label", `${KIND_TITLE[hit.kind] || "File"}, ${nameOf(hit.path)}, ${reasonOf(hit)}`);
  const picture = element("div", "picture");
  picture.append(cellPicture(hit));
  if (hit.kind !== "image" && hit.kind !== "screenshot") {
    const badge = element("span", "kind-badge");
    badge.innerHTML = ICONS[hit.kind] || ICONS.doc;
    picture.append(badge);
  }
  const place = placeOf(hit);
  if (place) picture.append(element("span", "place on-image", place));
  // The copies surface (B0 UI round, 2026-12-07): the cell says the content has
  // more than one copy; the panel's preview lists every path. The class is
  // `copies-badge`, NOT `copies`: the preview's `.copies` container rule matches
  // any `.copies` and polluted this pill (the panel's same collision, 2026-12-12).
  if (hit.paths && hit.paths.length > 1) {
    const extra = hit.paths.length - 1;
    picture.append(element("span", "place on-image copies-badge",
      `+${extra} ${extra === 1 ? "copy" : "copies"}`));
  }
  item.append(picture, element("div", "name", "‎" + nameOf(hit.path)), folderLine(folderOf(hit)));
  wire(item, hit);
  return item;
}

/// The picture of a cell: the photo or screenshot, the frame or page that matched (from the helper, once the cell
/// scrolls into view), a document's passage in small print, or the kind's icon.
function cellPicture(hit) {
  if (hit.kind === "audio") return bigIcon("audio");
  const what = renderOf(hit);
  if (what) {
    const image = element("img", hit.kind === "pdf" ? "page" : "");
    image.alt = "";
    image.dataset.render = JSON.stringify([...what, Math.round(240 * (window.devicePixelRatio || 1))]);
    thumbnails.observe(image);
    return image;
  }
  if (hit.kind === "doc" && hit.excerpt) {
    const card = element("div", "text-card");
    card.dir = "auto";
    card.innerHTML = marked(hit.excerpt.slice(0, 600));
    return card;
  }
  return bigIcon(hit.kind, true);
}

function bigIcon(kind, quiet) {
  const icon = element("div", "big-icon" + (quiet ? " quiet" : ""));
  icon.innerHTML = ICONS[kind] || ICONS.doc;
  return icon;
}

/// Thumbnail painting (the People-panel freeze, LAW 2026-11-25): an async <img> decode
/// repaints its own rectangle and lands OVER the panel above the grid — so thumbnails are
/// QUEUED while the panel is open, flushed in one go when it closes.
const pendingThumbs = [];
function paintThumb(image, file) {
  image.src = fileURL(file);
  const owner = image.closest("[data-path]");
  if (owner) owner.dataset.thumb = file;   // the picture under the pointer when it's dragged out
}
function flushThumbs() {
  for (const [image, file] of pendingThumbs.splice(0)) paintThumb(image, file);
}

/// Pictures are asked of the helper as their cells come into view: a search can show a hundred of them.
const thumbnails = new IntersectionObserver((entries) => {
  for (const entry of entries) {
    if (!entry.isIntersecting) continue;
    const image = entry.target;
    thumbnails.unobserve(image);
    const [kind, loc, pixels] = JSON.parse(image.dataset.render);
    const path = image.closest("[data-path]").dataset.path;
    rendered(path, kind, loc, pixels)
      .then((file) => {
        // Freeze while the People panel is open (measured 2026-11-25, round two of
        // "Its still transparent"): queue, do not paint — see the paintThumb note.
        if (anchored) { pendingThumbs.push([image, file]); return; }
        paintThumb(image, file);
      })
      .catch(() => image.replaceWith(bigIcon(kind === "image" ? "image" : kind, true)));
  }
}, { root: $content, rootMargin: "300px" });

function folderLine(text, tag = "div") {
  const line = element(tag, "folder");
  const inner = document.createElement("bdi");
  inner.textContent = text;
  line.append(inner);
  line.title = text;
  return line;
}

function weakerToggle() {
  const count = state.weaker.length;
  const toggle = element("button", "weaker-toggle" + (state.showWeaker ? " open" : ""));
  toggle.innerHTML = ICONS.chevron;
  toggle.append(state.showWeaker ? "Weaker matches" : `${count} weaker ${count === 1 ? "match" : "matches"}`);
  toggle.onmousedown = (event) => event.preventDefault();
  toggle.onclick = () => {
    state.showWeaker = !state.showWeaker;
    if (!rows().some((hit) => rowKey(hit) === state.selection)) state.selection = rowKey(rows()[0] ?? {}) ?? null;
    const scroll = $content.scrollTop;
    renderContent();
    $content.scrollTop = scroll;
    renderSide();
  };
  return toggle;
}

/// Code results, one under another: the file, where in its repo, the lines that matched.
function codeList() {
  const box = element("div", "code-list");
  for (const hit of state.ranked) box.append(codeRow(hit));
  if (state.weaker.length) {
    box.append(weakerToggle());
    if (state.showWeaker) for (const hit of state.weaker) box.append(codeRow(hit, true));
  }
  return box;
}

function codeRow(hit, weaker) {
  const item = element("div", "row" + (rowKey(hit) === state.selection ? " selected" : "") + (weaker ? " weaker-results" : ""));
  item.dataset.path = hit.path;
  item.dataset.key = rowKey(hit);
  item.setAttribute("role", "option");
  const icon = element("div", "icon");
  icon.innerHTML = ICONS.code;
  const text = element("div", "text");
  const head = element("div", "head");
  head.append(element("span", "title", "‎" + nameOf(hit.path)));
  const place = placeOf(hit);
  if (place) head.append(element("span", "place", place));
  head.append(folderLine(folderOf(hit), "span"));
  text.append(head);
  if (hit.excerpt) {
    const lines = element("div", "lines");
    lines.innerHTML = marked(hit.excerpt);
    text.append(lines);
  }
  item.append(icon, text);
  wire(item, hit);
  return item;
}

/// A result's clicks: one selects it, two open it, the other button offers what to do with the file. The field keeps
/// the keyboard (as on the Mac: ← → move the selection once you've picked a result).
function wire(item, hit) {
  // Dragged out of the window, the file goes along (to a file manager, a mail, a chat). On Linux, WebKit's own drag with
  // the file's address: GTK starts it from the press, as Wayland wants (a drag started later is refused).
  if (isLinux) {
    item.draggable = true;
    item.ondragstart = (event) => {
      const address = "file://" + hit.path.split("/").map(encodeURIComponent).join("/");
      event.dataTransfer.setData("text/uri-list", address);
      event.dataTransfer.setData("text/plain", hit.path);
      event.dataTransfer.effectAllowed = "copy";
    };
  }
  // Elsewhere: pressed and moved a little, the system's drag (which needs the button down).
  item.onmousedown = (event) => {
    if (event.button !== 0 || isLinux) return;
    event.preventDefault();
    const [x, y] = [event.clientX, event.clientY];
    const moved = (move) => {
      if (Math.hypot(move.clientX - x, move.clientY - y) < 6) return;
      done();
      invoke("drag_out", { path: hit.path, icon: item.dataset.thumb || null }).catch(() => {});
    };
    const done = () => {
      window.removeEventListener("mousemove", moved);
      window.removeEventListener("mouseup", done);
    };
    window.addEventListener("mousemove", moved);
    window.addEventListener("mouseup", done);
  };
  item.onclick = () => select(rowKey(hit));
  item.ondblclick = () => open(hit);
  item.oncontextmenu = (event) => {
    event.preventDefault();
    select(rowKey(hit));
    showMenu(event.clientX, event.clientY, [
      ["Open", () => open(hit)],
      [`Show in ${FILE_MANAGER}`, () => reveal(hit)],
      // Find like this (#162/#121): pictures only — the engine has no picture
      // vector for a document row, so no doc/video/audio gets a dead item.
      ...(["image", "screenshot"].includes(hit.kind)
        ? [["Find like this", () => findLike(hit), `${MOD}9`]] : []),
      null,
      ["Copy", () => invoke("copy_file", { path: hit.path }).catch(failed)],
      ["Copy Path", () => copyPathText({ preventDefault: () => {} }, hit, true, true)],
      ["Copy Relative Path", () => copyPathText({ preventDefault: () => {} }, hit, true, false)],
    ]);
  };
}

function select(key) {
  state.selection = key;
  state.navigated = true;
  for (const item of $content.querySelectorAll("[data-key]")) item.classList.toggle("selected", item.dataset.key === key);
  $content.querySelector(".selected")?.scrollIntoView({ block: "nearest" });
  renderSide();
  if (!$big.hidden) renderBig();
}

/// Arrows move through the grid: ↑ ↓ by a row, ← → by one.
function move(step) {
  const shown = rows();
  if (!shown.length) return;
  const index = shown.findIndex((hit) => rowKey(hit) === state.selection);
  select(rowKey(shown[Math.max(0, Math.min(shown.length - 1, (index < 0 ? -1 : index) + step))]));
}

/// The grid's columns right now (↑ ↓ move by a row); a list has one.
function columns() {
  const grid = $content.querySelector(".grid");
  return grid ? getComputedStyle(grid).gridTemplateColumns.split(" ").length : 1;
}

function open(hit) {
  openResult(hit).catch(failed);
}

function reveal(hit) {
  invoke("reveal", { path: hit.path }).catch(failed);
}

/// `Find like this` (#162/#121, 2026-11-25): the reference picture rides the
/// daemon verb as its local path (the shell IS local — `render` is the
/// server-supplied-path precedent; the REST law of media handles is the
/// server's, not the desktop's). The engine embeds it with its media encoder
/// and ranks the pool: the same 2.0σ gate, the same filter chain, the same
/// verbatim rows, and the reference's own row drops out of its answer. The
/// chip filter and the Scope keeps ride the same fields as the query's
/// (the chip law — the engine's z's ride verbatim, the UI invents nothing).
async function findLike(hit) {
  if (!hit || !["image", "screenshot"].includes(hit.kind)) return;
  const generation = ++state.generation;
  clearTimeout(state.timer);
  state.navigated = false;
  state.error = null;
  state.warning = null;
  state.takenFrom = null;
  const filter = FILTERS.find((item) => item.key === state.filter);
  // The bar law (2026-11-27): the Scope panel and its keeps left the bar, so the
  // reference search rides the plain verb — and the People dropdown does not pool
  // it (the web UI states the same law: find-like answers pictures, the pool is a
  // text-search act). The Calendar window is a text-search pool too (round thirteen):
  // the chip leaves the verb alone here. The verb's `under`/`ext`/`after`/`before`
  // fields stay published for CLI/API clients; the UI sends none of them.
  try {
    const all = await ask({ op: "find_similar", path: hit.path, limit: LIMIT });
    const shown = filter
      ? await ask({ op: "find_similar", path: hit.path, limit: LIMIT,
                    kinds: filter.kinds }) : all;
    if (generation !== state.generation) return;
    const counts = {};
    for (const row of shown.hits.slice(0, shown.strong)) {
      const key = FILTER_OF_KIND[row.kind];
      counts[key] = (counts[key] || 0) + 1;
    }
    Object.assign(state, { counts, meaning: shown.meaning, hasResults: true, showWeaker: false,
                           ranked: shown.hits.slice(0, shown.strong),
                           weaker: shown.hits.slice(shown.strong),
                           findFrom: shown.found_from || { path: hit.path, kind: hit.kind },
                           warning: shown.warning || null });
    state.selection = null;
    if (!rows().some((row) => rowKey(row) === state.selection)) state.selection = rowKey(rows()[0] ?? {}) ?? null;
    render();
  } catch (error) {
    if (generation !== state.generation) return;
    state.error = String(error);
    renderStatus();
  }
}

function failed(error) {
  state.error = String(error);
  renderStatus();
}

// MARK: What shows instead of results

/// Nothing typed yet: the app's mark, a pointer to the field above, examples to click (each with the kind it finds),
/// what's indexed, and the shortcut. A click anywhere else puts the cursor in the field.
function home() {
  const box = element("div", "center home");
  const examples = element("div", "examples");
  const shown = [...EXAMPLES, ...(state.info.hasCode ? [["code: where the settings are saved", "code"]] : [])];
  for (const [text, kind] of shown) {
    const example = element("button", "example");
    example.innerHTML = ICONS[FILTERS.find((filter) => filter.key === kind)?.icon ?? kind];
    example.append(text);
    example.title = `Search for “${text}”`;
    example.onmousedown = (event) => event.preventDefault();
    example.onclick = () => setQuery(text);
    examples.append(example);
  }
  box.append(brandMark(), element("h1", "", "Describe it. Dig it up."),
             element("p", "", "Type what you remember in the search field above: what's in it, what it looks or sounds "
                     + "like, or words from it."),
             element("div", "try", "TRY"), examples, about());
  box.onmousedown = (event) => { if (!event.target.closest("button")) event.preventDefault(); };
  box.onclick = (event) => { if (!event.target.closest("button")) $query.focus(); };
  return box;
}

/// What's in the index ("136 screenshots, 104 images… in Pictures and Documents") and the shortcut.
function about() {
  const box = element("div", "about");
  const kinds = state.indexed && KIND_ORDER.filter((kind) => state.indexed[kind] > 0);
  if (kinds?.length) {
    const line = element("div", "line");
    const counts = element("div", "kind-counts");
    for (const kind of kinds) {
      const item = element("span");
      item.innerHTML = ICONS[kind];
      item.append(state.indexed[kind].toLocaleString());
      counts.append(item);
    }
    counts.title = kinds.map((kind) => counted(kind, state.indexed[kind])).join(", ");
    line.append(counts, element("span", "", `in ${folderNames()}`));
    box.append(line);
  } else if (state.app.searchable > 0) {
    box.append(element("div", "line", `${state.app.searchable.toLocaleString()} files to search in ${folderNames()}`));
  }
  if (state.info.hotkey) {
    const line = element("div", "line");
    const caps = element("span", "keycaps");
    for (const key of keysOf(state.info.hotkey)) caps.append(element("span", "keycap", key));
    line.append(caps, element("span", "", "opens DigUp from any app"));
    box.append(line);
  }
  return box;
}

/// "1 screenshot", "25 PDFs", "6 audio files"
function counted(kind, count) {
  const [one, many] = COUNTED[kind] || ["file", "files"];
  return `${count.toLocaleString()} ${count === 1 ? one : many}`;
}

/// "Pictures, Documents and Videos", or "5 folders".
function folderNames() {
  const names = state.info.folders.map((folder) => folder.split(/[\\/]/).filter(Boolean).pop() || folder);
  return names.length <= 3 ? new Intl.ListFormat("en", { type: "conjunction" }).format(names) : `${names.length} folders`;
}

/// "Ctrl+Shift+Space" as keys; a Mac's "⇧⌘Space" too.
function keysOf(hotkey) {
  if (hotkey.includes("+")) return hotkey.split("+").filter(Boolean);
  const signs = [...hotkey.replace(/[^⌃⌥⇧⌘]/g, "")];
  return [...signs, hotkey.replace(/[⌃⌥⇧⌘]/g, "")].filter(Boolean);
}

function brandMark() {
  const mark = element("div", "mark");
  const icon = element("img");
  icon.src = "icon.png";
  icon.alt = "";
  mark.append(icon);
  return mark;
}

function chooseFolders() {
  const button = element("button", "button primary", "Choose Folders…");
  button.onclick = () => invoke("choose_folders").catch(failed);
  return centered(brandMark(), element("h2", "", "Choose folders to search"),
                  element("p", "", "DigUp only looks where you tell it to."), button);
}

function nothingFound() {
  const icon = element("div", "quiet-icon " + (isCode() ? "code" : "lens"));   // the glyph is CSS (window.css icon law)
  // `Find like this` answered empty (#162/#121): the reference has no look-alike
  // past the engine's gate — its own answer, relayed, warning included.
  if (state.findFrom) {
    return centered(icon, element("h3", "", "Nothing stands out next to this picture"),
                    element("p", "", "The engine shows only strong matches — pictures clearly "
                            + "alike. Try Find like this on one of the pictures you got."
                            + (state.warning ? ` (${state.warning})` : "")));
  }
  return centered(icon, element("h3", "", `No good matches for “${state.query.trim()}”`),
                  element("p", "", isCode() ? "Try saying what the code does, or a name that's in it."
                    : "Try describing what's in it: what you'd see or hear, or words you remember. "
                    + "DigUp shows only strong matches — rows standing out past its 2.0σ bar."));
}

/// "code:" with nothing after it (what to type), or without code folders (what code search is).
function codeHintOrOff() {
  const icon = element("div", "brand-icon");
  if (state.codePhase === "off") {
    const actions = element("div", "actions");
    const choose = element("button", "primary", "Choose Code Folders…");
    choose.onclick = () => invoke("choose_code_folders").catch(failed);
    actions.append(choose);
    return centered(icon, element("h3", "", "Code search is off"),
                    element("p", "", "DigUp can find code by what it does, in folders you choose for it. Code gets an "
                            + "index of its own and never shows up in other searches."), actions);
  }
  return centered(icon, element("h3", "", "Search your code"),
                  element("p", "", "Say what the code does, or type a name that's in it."));
}

function centered(...children) {
  const box = element("div", "center");
  box.append(...children);
  return box;
}

// MARK: The preview pane

let playing = null;   // the audio of the selected result, while it plays

function renderSide() {
  stopPlaying();
  const hit = state.hasResults && !state.codePhase && state.query.trim() ? selectedHit() : null;
  $side.hidden = !state.showsPreview || !hit;
  $side.replaceChildren();
  if (!hit) return;
  // The picked copy (if any) is what the picture, the facts and the actions act on.
  const view = sideHit(hit);
  const kids = [previewPicture(view), facts(view)];
  const copies = groupedCopies(hit);
  if (copies) kids.push(copiesBox(copies));
  kids.push(why(view), actions(view));
  $side.append(...kids);
}

/// The grouped hit's copies (the panel's copiesList, ported): every path the same bytes live
/// at, the representative badged "Best" (the engine's top-scoring copy — exact duplicates are
/// byte-identical, so any copy is the same picture; the paths are the substance). Picking a
/// copy makes it current: the picture and the facts above follow it, and Open/Show in the file
/// manager act on it. Each row also carries its own Open.
function copiesBox(hit) {
  const count = hit.paths.length - 1;
  const box = element("div", "copies");
  box.append(element("div", "copies-title",
    `${count} ${count === 1 ? "copy" : "copies"} — the same bytes live at these paths`));
  const list = element("div", "copies-list");
  const current = sideHit(hit);
  hit.paths.forEach((path, index) => {
    const row = element("div", "copy-row" + (current.path === path ? " current" : ""));
    const pick = element("button", "copy-pick");
    pick.type = "button";
    pick.setAttribute("aria-pressed", String(current.path === path));
    pick.title = index === 0
      ? "Best — the engine's top-scoring copy (exact duplicates are byte-identical, so any copy is the same picture)"
      : "Show this copy";
    if (index === 0) pick.append(element("span", "badge best", "Best"));
    pick.append(element("span", "copy-path", path));
    pick.onclick = () => { sideCopyPick = { key: rowKey(hit), index }; renderSide(); };
    const openBtn = element("button", "copy-open", "Open");
    openBtn.title = `Open ${nameOf(path)}`;
    openBtn.onclick = () => open({ ...hit, path });   // open() reports its own failures
    row.append(pick, openBtn);
    list.append(row);
  });
  box.append(list);
  box.append(element("div", "copies-note",
    "Open acts on the copy selected above — the picture and the details follow it."));
  return box;
}

/// The big picture: the photo or screenshot, the frame at the moment (it plays from there), the page, the moment in a
/// recording, the passage that matched, or the lines of code.
function previewPicture(hit) {
  const box = element("div", "preview-picture");
  if (hit.kind === "audio") {
    box.append(audioMoment(hit));
    box.style.height = "150px";
    return box;
  }
  if (hit.kind === "code") {
    box.append(codeLines(hit));
    addPlace(box, span(hit));
    return box;
  }
  if (hit.segment === "chunk") {
    box.append(passage(hit));
    const parts = Number(hit.info?.chunks || 0);
    if (hit.loc != null && parts > 1) addPlace(box, `Part ${Math.trunc(hit.loc)} of ${parts}`);
    return box;
  }
  const what = renderOf(hit);
  if (!what) {
    const placeholder = element("div", "placeholder");
    placeholder.innerHTML = ICONS[hit.kind] || ICONS.doc;
    placeholder.ondblclick = () => open(hit);
    box.append(placeholder);
    return box;
  }
  const frame = element("div", "frame");
  const image = element("img");
  image.alt = "";
  frame.append(image);
  // The cell's picture first (already drawn), then the bigger one.
  const small = renders.get(`${hit.path}|${what[0]}|${what[1]}|${Math.round(240 * (window.devicePixelRatio || 1))}`);
  small?.then((file) => { if (!image.dataset.big) image.src = fileURL(file); }).catch(() => {});
  rendered(hit.path, what[0], what[1], Math.round(300 * (window.devicePixelRatio || 1)))
    .then((file) => { image.dataset.big = "1"; image.src = fileURL(file); })
    .catch(() => {});
  image.ondblclick = () => open(hit);
  const place = placeOf(hit);
  if (place) {
    const marks = element("div", "marks" + (hit.kind === "video" ? " dim" : ""));
    marks.append(element("span", "place on-image", place));
    const duration = Number(hit.info?.duration || 0);
    if (hit.kind === "video" && hit.loc != null && duration > 0) {
      marks.append(momentBar(hit.loc, hit.loc_end ?? hit.loc + 3, duration));
    }
    frame.append(marks);
  }
  if (hit.kind === "video") {
    // ▶ plays it here from the moment that matched.
    const play = element("button", "play");
    play.innerHTML = ICONS.play;
    play.title = `Play from ${clock(hit.loc ?? 0)}`;
    play.onclick = () => {
      const video = element("video");
      video.controls = true;
      video.autoplay = true;
      // The media server's http URL — asset:// stalls in WebKitGTK's media
      // pipeline (the panel's picture() carries the measurement); the explicit
      // seek honours the matched moment where the #t= fragment alone would not.
      const at = hit.loc ?? 0;
      video.addEventListener("loadedmetadata", () => {
        if (at > 0) video.currentTime = at;
      }, { once: true });
      box.replaceChildren(video);
      mediaSrc(hit.path)
        .then((url) => { video.src = `${url}#t=${at}`; })
        .catch(() => { video.src = `${fileURL(hit.path)}#t=${at}`; });
    };
    frame.append(play);
  }
  box.append(frame);
  return box;
}

// MARK: The big preview (Space, as Quick Look on the Mac)

const $big = element("div", "big");
$big.hidden = true;
$big.onclick = (event) => { if (event.target === $big) closeBig(); };
document.body.append($big);

/// Space shows the selected result over the window, big; Space, Esc or a click beside it puts it away. The arrows move
/// through the results under it, and ↩ opens the one shown.
function toggleBig() {
  if (!$big.hidden) return closeBig();
  stopPlaying();
  $big.hidden = false;
  renderBig();
}

function closeBig() {
  $big.hidden = true;
  $big.replaceChildren();   // its video or sound stops with it
}

function renderBig() {
  const hit = state.hasResults && state.query.trim() ? selectedHit() : null;
  if (!hit) return closeBig();
  const sheet = element("div", "sheet");
  const head = element("div", "head");
  const title = element("div", "title");
  title.append(element("span", "name", nameOf(hit.path)));
  const place = placeOf(hit);
  if (place) title.append(element("span", "place", place));
  const opening = element("button", "primary", "Open");
  opening.onclick = () => { closeBig(); open(hit); };
  const close = element("button", "close", "×");
  close.title = "Close (Space)";
  close.onclick = closeBig;
  head.append(title, opening, close);
  // Find like this (#162/#121): the big look carries the picture action too —
  // the space where the photo is best seen is where "more like this" is asked.
  if (["image", "screenshot"].includes(hit.kind)) {
    const find = element("button", "", "Find like this");
    find.title = `Find pictures like this one (${MOD}9)`;
    find.onclick = () => { closeBig(); findLike(hit); };
    head.append(find);
  }
  sheet.append(head, bigView(hit));
  $big.replaceChildren(sheet);
}

/// The result as big as the window allows: the picture or the page, the video or the recording from the moment, the
/// passage or the lines of code.
function bigView(hit) {
  const view = element("div", "view");
  if (hit.kind === "code" || hit.segment === "chunk") {
    view.classList.add("text");
    view.append(hit.kind === "code" ? codeLines(hit) : passage(hit));
    return view;
  }
  if (hit.kind === "video" || hit.kind === "audio") {
    const media = element(hit.kind === "video" ? "video" : "audio");
    media.controls = true;
    media.autoplay = true;
    // The media server's http URL — asset:// stalls in WebKitGTK's media pipeline
    // (the panel's picture() carries the measurement); the explicit seek honours
    // the matched moment.
    const at = hit.loc ?? 0;
    media.addEventListener("loadedmetadata", () => {
      if (at > 0) media.currentTime = at;
    }, { once: true });
    view.append(media);
    mediaSrc(hit.path)
      .then((url) => { media.src = `${url}#t=${at}`; })
      .catch(() => { media.src = `${fileURL(hit.path)}#t=${at}`; });
    return view;
  }
  const what = renderOf(hit);
  if (!what) {
    const placeholder = element("div", "placeholder");
    placeholder.innerHTML = ICONS[hit.kind] || ICONS.doc;
    view.append(placeholder);
    return view;
  }
  const image = element("img");
  image.alt = "";
  const extension = hit.path.split(".").pop().toLowerCase();
  if (what[0] === "image" && SHOWN_AS_IS.has(extension)) {
    image.src = fileURL(hit.path);
  } else {
    const pixels = Math.round(Math.max(innerWidth, innerHeight) * (window.devicePixelRatio || 1));
    rendered(hit.path, what[0], what[1], pixels).then((file) => { image.src = fileURL(file); }).catch(() => {});
  }
  image.ondblclick = () => { closeBig(); open(hit); };
  view.append(image);
  // Issue #99: the big look shows its highlighted hits too. The page image carries the
  // picture; the sentence the engine matched rides on the sheet below it, the query's own
  // words marked (the passage marking, the same spelling as the list and the quick panel).
  if (hit.excerpt) {
    const strip = element("div", "found-here");
    strip.innerHTML = highlighted(hit.excerpt, state.query, foundWords(hit.excerpt));
    if (isRightToLeft(hit.excerpt)) strip.dir = "rtl";
    view.append(strip);
  }
  return view;
}

function addPlace(box, text) {
  if (!text) return;
  box.style.position = "relative";
  box.append(element("span", "place on-image", text));
}

/// Where a moment sits in a recording: a track with the matched stretch lit (and where playback is).
function momentBar(start, end, duration, playhead) {
  const bar = element("div", "moment-bar");
  const from = Math.max(0, Math.min(1, start / duration)), to = Math.max(from, Math.min(1, end / duration));
  const lit = element("div", "lit");
  lit.style.left = `${from * 100}%`;
  lit.style.width = `${(to - from) * 100}%`;
  bar.append(lit);
  if (playhead != null) {
    const head = element("div", "head");
    head.style.left = `${Math.max(0, Math.min(1, playhead / duration)) * 100}%`;
    bar.append(head);
  }
  bar.title = `At ${clock(start)} of ${clock(duration)}`;
  return bar;
}

/// An audio result: the stretch that matched on the file's timeline, and ▶ to hear it from there.
function audioMoment(hit) {
  const box = element("div", "audio-moment");
  const start = hit.loc ?? 0, end = hit.loc_end ?? start + 30;
  const duration = Number(hit.info?.duration || 0);
  const controls = element("div", "controls");
  const wave = element("div", "wave");
  wave.innerHTML = ICONS.audio;
  const toggle = element("button", "toggle play-icon");
  toggle.innerHTML = ICONS.play;
  toggle.title = `Play from ${clock(start)}`;
  controls.append(wave, toggle);
  const line = element("div", "span", `${clock(start)} – ${clock(end)}` + (duration ? ` of ${clock(duration)}` : ""));
  let bar = duration > 0 ? momentBar(start, end, duration) : null;
  box.append(controls, ...(bar ? [bar] : []), line);
  const showPlaying = () => {
    const on = playing != null && !playing.paused;
    toggle.innerHTML = on ? ICONS.pause : ICONS.play;
    toggle.classList.toggle("play-icon", !on);
  };
  toggle.onclick = () => {
    if (!playing) {
      // The media server's http URL — asset:// stalls in WebKitGTK's media
      // pipeline (the panel's picture() carries the measurement). play() before
      // the src lands is play-pending: it starts when the media can.
      const audio = new Audio();
      audio.addEventListener("loadedmetadata", () => {
        if (start > 0) audio.currentTime = start;
      }, { once: true });
      mediaSrc(hit.path)
        .then((url) => { audio.src = `${url}#t=${start}`; })
        .catch(() => { audio.src = `${fileURL(hit.path)}#t=${start}`; });
      audio.ontimeupdate = () => {
        line.textContent = `${clock(audio.currentTime)} – playing from ${clock(start)}`;
        if (bar) {
          const moved = momentBar(start, end, duration, audio.currentTime);
          bar.replaceWith(moved);
          bar = moved;
        }
      };
      audio.onplay = audio.onpause = showPlaying;
      audio.onended = () => {
        stopPlaying();
        showPlaying();
      };
      playing = audio;
    }
    if (playing.paused) playing.play().catch(() => {});
    else playing.pause();
  };
  return box;
}

function stopPlaying() {
  if (!playing) return;
  playing.pause();
  playing.removeAttribute("src");
  playing = null;
}

/// The part of a document that matched, on a page, the words marked.
function passage(hit) {
  const page = element("div", "passage");
  const found = foundWords(hit.excerpt);
  const show = (text) => {
    page.dir = isRightToLeft(text) ? "rtl" : "ltr";
    page.innerHTML = highlighted(passageAround(text, [...found, ...queryWords(state.text)]), state.text, found);
  };
  show((hit.excerpt ?? "").replace(/[«»]/g, ""));
  ask({ op: "text", segment: hit.segment_id, code: false })
    .then((reply) => { if (reply.text) show(reply.text); })
    .catch(() => {});
  page.ondblclick = () => open(hit);
  return page;
}

/// The lines of code that matched, numbered as in the file: the query's words marked, the line it opens at lit, and
/// scrolled to it. A notebook's cells have no line numbers of their own, so theirs count from 1.
function codeLines(hit) {
  const box = element("div", "code-lines");
  const first = hit.segment === "lines" ? Math.max(1, Math.trunc(hit.loc ?? 1)) : 1;
  const focus = hit.segment === "lines" && hit.focus != null ? Math.trunc(hit.focus) - first : null;
  const found = foundWords(hit.excerpt);
  const show = (text) => {
    const lines = text.split(/\r?\n/).map((line) => line.replaceAll("\t", "    "));
    const width = String(first + Math.max(lines.length, 1)).length;
    box.replaceChildren();
    let firstMarked = null;
    lines.forEach((line, offset) => {
      const row = element("div", "line" + (offset === focus ? " focus" : ""));
      const number = element("span", "number", String(first + offset));
      number.style.width = `${width}ch`;
      const code = element("span");
      code.innerHTML = highlighted(line || " ", state.text, found);
      if (firstMarked == null && code.querySelector("mark")) firstMarked = offset;
      row.append(number, code);
      box.append(row);
    });
    const target = focus ?? firstMarked;
    if (target != null && target > 3) box.children[target - 2]?.scrollIntoView({ block: "start" });
  };
  ask({ op: "text", segment: hit.segment_id, code: true })
    .then((reply) => show(reply.text || (hit.excerpt ?? "").replace(/[«»]/g, "")))
    .catch(() => show((hit.excerpt ?? "").replace(/[«»]/g, "")));
  box.ondblclick = () => open(hit);
  return box;
}

function facts(hit) {
  const box = element("div", "facts");
  const title = element("div", "title", "‎" + nameOf(hit.path));
  title.title = nameOf(hit.path);
  const folder = folderLine(folderOf(hit), "button");
  folder.title = `Show in ${FILE_MANAGER}`;
  folder.onclick = () => reveal(hit);
  box.append(title, folder, element("div", "details", details(hit)));
  return box;
}

/// "Matches the frame at 0:06", and the words it has, if any.
function why(hit) {
  const box = element("div", "why");
  const reason = element("div", "reason" + (matchedMeaning(hit) ? "" : " words"));
  reason.innerHTML = matchedMeaning(hit) ? ICONS.found : ICONS.words;
  reason.append(element("span", "", reasonOf(hit)));
  box.append(reason);
  // Code shows its lines above, the words marked there.
  if (hit.excerpt && hit.kind !== "code") {
    const excerpt = element("div", "excerpt");
    excerpt.dir = "auto";
    excerpt.innerHTML = marked(hit.excerpt);
    box.append(excerpt);
  }
  return box;
}

function actions(hit) {
  const box = element("div", "actions");
  const openButton = element("button", "primary", "Open");
  openButton.onclick = () => open(hit);
  const revealButton = element("button", "", `Show in ${FILE_MANAGER}`);
  revealButton.onclick = () => reveal(hit);
  box.append(openButton, revealButton);
  // Find like this (#162/#121): the picture rows carry the side-panel action —
  // the same ask the context menu item makes.
  if (["image", "screenshot"].includes(hit.kind)) {
    const findButton = element("button", "", "Find like this");
    findButton.title = `Find pictures like this one (${MOD}9)`;
    findButton.onclick = () => findLike(hit);
    box.append(findButton);
  }
  return box;
}

// MARK: The status bar

function renderStatus() {
  const app = state.app;
  $("status-line").textContent = app.line || "";
  const ring = $("ring");
  ring.hidden = app.progress == null;
  if (app.progress != null) {
    const length = 2 * Math.PI * 4.6;
    ring.innerHTML = `<svg viewBox="0 0 12 12"><circle class="track" cx="6" cy="6" r="4.6"/><circle class="done" cx="6" `
      + `cy="6" r="4.6" stroke-dasharray="${(length * Math.max(0.02, app.progress)).toFixed(2)} ${length.toFixed(2)}"/></svg>`;
  }
  let count = "";
  if (state.error) count = `DigUp's helper: ${state.error}`;
  else if (state.hasResults && state.query.trim()) {
    const strong = state.ranked.length, weaker = state.weaker.length;
    // #151 (2026-11-25): the gate's own words — every row the engine publishes
    // cleared its 2.0σ significance bar; few rows on a small index is the
    // corpus's size, said plainly. The engine's warning rides verbatim when
    // it answers one.
    count = app.caveat || (!state.meaning ? "Words only: meaning search isn't available"
      : (state.findFrom ? `Find like this · ${state.findFrom.kind} · ` : "")
        // The window the answer ran on, spelled by the engine (`taken_from`): the z's and the
        // strong count are the window's, and the line says so rather than letting them read as
        // the whole field's (`METADATA.md` §3).
        + (state.takenFrom
            ? `Taken ${state.takenFrom.from_day} → ${state.takenFrom.to_day} · ` : "")
        + `${strong} ${strong === 1 ? "result" : "results"}`
        + (weaker ? ` · ${weaker} weaker` : "")
        + (strong ? " · only strong matches shown" : "")
        + (state.warning ? ` · ${state.warning}` : ""));
  }
  $("count").textContent = count;
  renderUpdate(app.update);
}

/// An update waiting (updates.rs), as on the Mac: a line on the right of the status bar, then its download.
function renderUpdate(update) {
  const button = $("update");
  button.hidden = !update;
  if (!update) return;
  const text = update.state === "downloading"
    ? `Downloading DigUp ${update.version}…` + (update.percent != null ? ` ${update.percent}%` : "")
    : update.state === "installing" ? `Installing DigUp ${update.version}…` : `DigUp ${update.version} is available`;
  button.innerHTML = '<svg viewBox="0 0 12 12"><circle cx="6" cy="6" r="6" fill="currentColor"/>'
    + '<path d="M6 3v5M3.8 6l2.2 2.2L8.2 6" fill="none" stroke="white" stroke-width="1.4" stroke-linecap="round" '
    + 'stroke-linejoin="round"/></svg>';
  button.append(text);
  button.disabled = update.state !== "available";
}

// MARK: Menus

/// A small menu at (x, y): [title, action, shortcut?, enabled?] items, null for a line between them.
function showMenu(x, y, items) {
  $menu.replaceChildren();
  for (const item of items) {
    if (!item) {
      $menu.append(element("hr"));
      continue;
    }
    const [title, action, shortcut, enabled = true] = item;
    const button = element("button", "", title);
    button.setAttribute("role", "menuitem");
    button.disabled = !enabled;
    if (shortcut) button.append(element("span", "shortcut", shortcut));
    button.onmousedown = (event) => event.preventDefault();
    button.onclick = () => {
      hideMenu();
      action();
    };
    $menu.append(button);
  }
  $menu.hidden = false;
  const { width, height } = $menu.getBoundingClientRect();
  $menu.style.left = `${Math.max(4, Math.min(x, innerWidth - width - 4))}px`;
  $menu.style.top = `${Math.max(4, Math.min(y, innerHeight - height - 4))}px`;
}

function hideMenu() {
  $menu.hidden = true;
}

/// ⋯: what the tray's menu has, for desktops without a tray.
function showMainMenu() {
  const button = $("more").getBoundingClientRect();
  const folders = state.info.folders.length > 0, paused = state.app.paused === true;
  showMenu(button.right - 200, button.bottom + 4, [
    ["Choose Folders…", () => invoke("choose_folders").catch(failed)],
    ["Index Now", () => invoke("index_now").catch(failed), null, folders && state.app.busy === false],
    [paused ? "Resume Indexing" : "Pause Indexing", () => invoke("pause_indexing", { paused: !paused }).catch(failed),
     null, folders],
    null,
    ["Settings…", () => invoke("open_settings").catch(failed), `${MOD},`],
    state.app.update
      ? [`Update to DigUp ${state.app.update.version}…`, () => invoke("offer_update").catch(failed), null,
         state.app.update.state === "available"]
      : ["Check for Updates…", () => invoke("check_for_updates").catch(failed)],
    null,
    ["Quit DigUp", () => invoke("quit_app").catch(failed)],
  ]);
}

document.addEventListener("mousedown", (event) => {
  if (!$menu.hidden && !$menu.contains(event.target)) hideMenu();
});
window.addEventListener("blur", hideMenu);

// MARK: Keys and events

$query.addEventListener("input", queryChanged);
$query.addEventListener("compositionstart", () => {
  state.composing = true;
  clearTimeout(state.timer);
  ++state.generation;   // replies for the previous query must not interrupt conversion
});
$query.addEventListener("compositionend", () => {
  state.composing = false;
  queryChanged();
});
// A click back in the field: ← → move the cursor again (after picking a result, they moved the selection).
$query.addEventListener("mousedown", () => { state.navigated = false; });
$("clear").onmousedown = (event) => event.preventDefault();
$("clear").onclick = () => setQuery("");
$("toggle-preview").onmousedown = (event) => event.preventDefault();
$("toggle-preview").onclick = () => {
  state.showsPreview = !state.showsPreview;
  updatePreviewButton();
  renderSide();
};
$("settings").onmousedown = (event) => event.preventDefault();
$("settings").onclick = () => invoke("open_settings").catch(failed);
$("settings").title = `Settings (${MOD},)`;
$("more").onmousedown = (event) => event.preventDefault();
$("more").onclick = () => ($menu.hidden ? showMainMenu() : hideMenu());
$("status-line").onclick = () => invoke("choose_folders").catch(failed);
$("update").onclick = () => invoke("offer_update").catch(failed);
$kinds.onmousedown = (event) => event.preventDefault();

function updatePreviewButton() {
  const button = $("toggle-preview");
  button.setAttribute("aria-pressed", String(state.showsPreview));
  button.title = state.showsPreview ? "Hide Preview" : "Show Preview";
  button.setAttribute("aria-label", button.title);
}

document.addEventListener("keydown", (event) => {
  if (state.composing || event.isComposing) return;   // an input method is composing: its keys
  const modifier = isMac ? event.metaKey : event.ctrlKey;
  const plain = !event.altKey && !event.shiftKey && !event.ctrlKey && !event.metaKey;
  if (anchored && event.key === "Escape") { event.preventDefault(); closeAnchored(); return; }
  if (!$menu.hidden && event.key === "Escape") {
    event.preventDefault();
    hideMenu();
    return;
  }
  if (modifier && event.shiftKey && !event.altKey) {
    // Ctrl+Shift+C / Ctrl+Shift+R on a result: its path as text, absolute or inside its search folder
    // (issue #148). Text selected in the field/page keeps its own copy — copyPathText declines then.
    const key = event.key.toLowerCase();
    if (key === "c" || key === "r") {
      copyPathText(event, state.hasResults && state.query.trim() ? selectedHit() : null,
                   state.navigated, key === "c");
      return;
    }
  }
  if (modifier && !event.altKey && !event.shiftKey) {
    const number = Number(event.key);
    if (number >= 1 && number <= 6) {
      event.preventDefault();
      setFilter(number === 1 ? null : FILTERS[number - 2].key);
      return;
    }
    if (number === 7 && state.info.hasCode) {
      event.preventDefault();
      setFilter("code");
      return;
    }
    if (number === 9) {
      // Find like this (#162/#121): the selected picture. findLike guards the
      // kind itself — a document/sound row declines, the key stays calm.
      // (8 was the Names chip's key, #66 — the bar law retired the chip, 2026-11-27,
      // and the key went with it; the kind chips stay 1..6, Code 7.)
      event.preventDefault();
      findLike(state.hasResults && state.query.trim() ? selectedHit() : null);
      return;
    }
    switch (event.key.toLowerCase()) {
      case ",":
        event.preventDefault();
        invoke("open_settings").catch(failed);
        return;
      case "w":
        event.preventDefault();
        invoke("close_window").catch(() => {});
        return;
      case "c":
        copyResult(event, state.hasResults && state.query.trim() ? selectedHit() : null, state.navigated);
        return;
      case "f":
      case "l":
        event.preventDefault();
        $query.focus();
        $query.select();
        state.navigated = false;
        return;
    }
  }
  switch (event.key) {
    case " ":
      // After the arrows or a click: the big preview. While typing: a space.
      if (!plain || !(state.navigated || !$big.hidden) || !state.hasResults || !state.query.trim() || !selectedHit()) return;
      event.preventDefault();
      toggleBig();
      return;
    case "ArrowDown":
    case "ArrowUp":
      if (!plain || !rows().length) return;
      event.preventDefault();
      move(event.key === "ArrowDown" ? columns() : -columns());
      return;
    case "ArrowLeft":
    case "ArrowRight":
      if (!plain || !state.navigated || !rows().length) return;
      event.preventDefault();
      move(event.key === "ArrowRight" ? 1 : -1);
      return;
    case "Enter": {
      const hit = state.hasResults && state.query.trim() ? selectedHit() : null;
      if (!hit) return;
      if (modifier && !event.altKey && !event.shiftKey) reveal(hit);
      else if (plain) open(hit);
      else return;
      closeBig();
      event.preventDefault();
      return;
    }
    case "Escape":
      if (!$big.hidden) {
        event.preventDefault();
        closeBig();
        return;
      }
      if (!$query.value) return;
      event.preventDefault();
      setQuery("");
      return;
  }
  // Typing anywhere goes to the field.
  if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey
      && document.activeElement !== $query && !window.getSelection()?.toString()) {
    $query.focus();
  }
});

tauri.event.listen("state", ({ payload }) => {
  const before = state.app;
  state.app = payload;
  // Code search turned on or off (Settings): the Code chip, the examples, a code: search.
  if (payload.hasCode != null && payload.hasCode !== state.info.hasCode) {
    state.info.hasCode = payload.hasCode;
    if (isCode() && state.query.trim()) run(); else render();
  }
  renderStatus();
  if (payload.searchable !== before.searchable || payload.files !== before.files) loadIndexed();
});

// The panel handed its search over (Ctrl+O, "Show all…"): this window was already open.
tauri.event.listen("window-search", ({ payload }) => {
  state.filter = payload.kind || null;
  setQuery(payload.query || "");
  $query.focus();
});

window.addEventListener("focus", () => { ask({ op: "prewarm" }).catch(() => {}); loadPeople(); });
// A page scroll moves the content, not the anchored panel: the menu closes with it. LAW
// 2026-11-25: the panel's OWN overflow is a scroll target — never a dismissal.
window.addEventListener("scroll", (event) => {
  if (anchored && anchored.menu.contains(event.target)) return;
  closeAnchored();
}, { passive: true, capture: true });

// Its size, for the next time it opens (the shell keeps it when the window closes).
let sizeTimer = null;
function reportSize() {
  invoke("window_resized", { width: window.innerWidth, height: window.innerHeight }).catch(() => {});
}
window.addEventListener("resize", () => {
  clearTimeout(sizeTimer);
  sizeTimer = setTimeout(reportSize, 300);
});
reportSize();

/// What's indexed of each kind under the chosen folders (the home's counts), at most every two seconds while indexing.
let indexedTimer = null;
function loadIndexed() {
  if (indexedTimer) return;
  indexedTimer = setTimeout(async () => {
    indexedTimer = null;
    try {
      const reply = await ask({ op: "summaries" });
      const kinds = {};
      for (const root of reply.roots || []) {
        for (const [kind, count] of Object.entries(root.kinds || {})) kinds[kind] = (kinds[kind] || 0) + count;
      }
      state.indexed = kinds;
      if (!state.query.trim() && state.info.folders.length) {
        $content.querySelector(".about")?.replaceWith(about());
      }
    } catch {
      // The home goes without the counts.
    }
  }, state.indexed ? 2000 : 0);
}

async function start() {
  const info = await invoke("window_info");
  state.info = { ...state.info, ...info };
  state.app = info.state || {};
  if (info.search) {
    state.filter = info.search.kind || null;
    $query.value = info.search.query || "";
    state.query = $query.value;
    $("clear").hidden = !state.query;
  }
  updatePreviewButton();
  render();
  loadIndexed();
  loadPeople();
  $query.focus();
  if (state.query) run();
  ask({ op: "prewarm" }).catch(() => {});
  if (info.debugQuery != null) debugSearch(info.debugQuery);
}

// Debug runs (--debug-window): type the query in, and once the results and their pictures are in, report what the
// window shows ("" reports the home).
function debugSearch(query) {
  if (!query) {
    setTimeout(report, 1500);
    return;
  }
  debugPending = true;
  setQuery(query);
}

function report() {
  debugPending = false;
  // With --debug-settings, Settings opens as its button opens it, and Settings reports once its page is up.
  if (state.info.debugSettings) {
    setTimeout(() => $("settings").click(), 500);
    return;
  }
  // --debug-copy: the selected result on the clipboard, as Ctrl+C puts it.
  if (state.info.debugCopy && selectedHit()) {
    invoke("copy_file", { path: selectedHit().path })
      .then(() => "copied", (error) => `not copied: ${error}`)
      .then((copied) => invoke("debug_report", { report: { copied, path: selectedHit()?.path } }));
  }
  // Dev snapshots (window.html?big): the selected result's big preview, as Space shows it.
  if (new URLSearchParams(location.search).has("big")) toggleBig();
  setTimeout(() => {
    const thumbs = [...$content.querySelectorAll(".cell img")];
    const big = $side.querySelector(".frame img, .passage, .code-lines, .audio-moment, .placeholder");
    invoke("debug_report", {
      report: {
        window: true,
        query: $query.value,
        filter: state.filter,
        kinds: [...$kinds.querySelectorAll(".chip")].map((chip) => chip.textContent + (chip.classList.contains("selected") ? " (selected)" : "")),
        results: state.ranked.map((hit) => nameOf(hit.path)),
        weaker: state.weaker.length,
        columns: columns(),
        selected: selectedHit() && nameOf(selectedHit().path),
        thumbnails: `${thumbs.filter((image) => image.complete && image.naturalWidth > 0).length} of ${thumbs.length} drawn`,
        preview: big && {
          what: big.className || big.tagName.toLowerCase(),
          loaded: big.tagName === "IMG" ? big.complete && big.naturalWidth > 0 : null,
          size: big.tagName === "IMG" ? `${big.naturalWidth}x${big.naturalHeight}` : null,
          text: big.tagName === "IMG" ? null : big.textContent.slice(0, 80),
        },
        facts: [...$side.querySelectorAll(".facts .title, .facts .folder, .facts .details, .why .reason span")].map((node) => node.textContent),
        home: $content.querySelector(".home") && [...$content.querySelectorAll(".about .line")].map((line) => line.textContent),
        status: [$("status-line").textContent, $("count").textContent],
      },
    }).catch(() => {});
  }, 1500);
}

start();
