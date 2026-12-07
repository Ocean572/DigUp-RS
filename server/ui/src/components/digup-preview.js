// digup-preview — the preview pane: what the desktop shows for the selection (panel.js
// `picture`), via the shared media templates (lib/media.js). The pane is laid out only
// in the `results` state (digup-app gates the section on data-page), so the "no hits
// yet" messages live in the centered idle/busy/none panels — this component draws the
// selection, and nothing else. The WEAKER sentinel row gets the fold message (↩ shows
// or folds them), as the vanilla pane had it.
import { LitElement, html, css } from "lit";
import { WEAKER } from "../lib/format.js";
import { pictureTemplate, factsTemplate } from "../lib/media.js";
import { controlCss, badgeCss } from "../styles/controls.js";

class DigupPreview extends LitElement {
  static properties = { hit: {}, weakerCount: {}, showWeaker: {},
    // The copies surface (B0 UI round, 2026-12-07): which copy of a grouped hit is
    // CURRENT — the picture and the facts render the current copy, and the Open /
    // Download buttons act on it (the user's law: the open button belongs to the
    // image on screen). Internal state; reset whenever the selection changes.
    copyIndex: { state: true } };

  // controlCss: Open / Download are `a.button-like` (lib/media.js) — the shared button
  // primitive, so they render as BUTTONS, not as underlined links (2026-11-08 UI brief).
  static styles = [controlCss, css`
    :host { display: block; }
    .message { display: flex; flex-direction: column; gap: 0.35rem; color: var(--soft);
      padding: 2rem 0.5rem; text-align: center; }
    .message strong { color: var(--text); }
    .picture img, .picture video { display: block; width: 100%; max-height: 60vh;
      object-fit: contain; border-radius: 8px; background: #000; }
    /* audio hits live in an audio-picture box (the pane gives it that class) —
       the old picture selector never matched them, so the control rendered at its ~300 px
       default in the pane. */
    .picture audio, .audio-picture audio { width: 100%; margin-top: 0.5rem; }
    .moment { color: var(--soft); font-size: 0.85rem; margin-top: 0.25rem; }
    .passage, .passage code { font: 0.85rem/1.5 var(--font-mono);
      white-space: pre-wrap; overflow-wrap: anywhere; max-height: 46vh; overflow: auto;
      border: 1px solid var(--edge); border-radius: 8px; padding: 0.6rem 0.8rem; background: var(--bg); }
    pre.excerpt { margin: 0.5rem 0 0; padding: 0.6rem 0.8rem; max-height: 20rem; overflow: auto;
      border: 1px solid var(--edge); border-radius: 8px; font: 0.85rem/1.4 var(--font-mono);
      white-space: pre-wrap; overflow-wrap: anywhere; background: var(--bg); }
    .audio-picture pre.excerpt { margin-top: 0.5rem; }
    .facts .title { font-weight: 600; overflow-wrap: anywhere; }
    .facts .line { color: var(--soft); font-size: 0.85rem; overflow-wrap: anywhere; }
    .facts .reason { margin-top: 0.45rem; font-size: 0.88rem; }
    .facts .buttons { display: flex; gap: 0.5rem; margin-top: 0.6rem; }
    .note { color: var(--soft); font-size: 0.82rem; margin-top: 0.4rem; }
    /* The copies surface (B0 UI round, 2026-12-07): the grouped hit's paths, each
       with its own Open. Layout only, tokens only; NO scroller and NO height cap —
       the bundle-wide no-scroller pin (test_media_ui forbids the vertical-scroll
       declaration outright); the list grows and the page scrolls. */
    .copies { margin-top: 0.9rem; border-top: 1px solid var(--line); padding-top: 0.6rem; }
    .copies-title { font-weight: 600; font-size: 0.9rem; overflow-wrap: anywhere; }
    .copies-list { list-style: none; margin: 0.4rem 0 0; padding: 0; display: flex;
      flex-direction: column; gap: 0.3rem; }
    .copy-row { display: flex; gap: 0.5rem; align-items: center; }
    .copy-pick { flex: 1; min-width: 0; display: flex; gap: 0.4rem; align-items: center;
      text-align: left; background: var(--field); color: var(--text);
      border: 1px solid var(--line); border-radius: var(--radius-md);
      padding: 0.35rem 0.6rem; font: inherit; cursor: pointer; }
    .copy-row.current .copy-pick { border-color: var(--accent); }
    .copy-path { overflow-wrap: anywhere; }
  `];

  constructor() {
    super();
    this._broken = new Set();
    this.hit = null;
    this.copyIndex = 0;
  }

  #broken = (hit) => this._broken.has(hit.media_id);
  #markBroken = (id) => { this._broken = new Set([...this._broken, id]); };

  // The copy selection belongs to the selection: a new hit resets to its own
  // representative. willUpdate (not updated) so the reset lands INSIDE the new
  // hit's first render — no frame of the old copy's current state.
  willUpdate(changed) { if (changed.has("hit")) this.copyIndex = 0; }

  updated(changed) { if (changed.has("hit")) this._broken = new Set(); }

  render() {
    const hit = this.hit;
    if (hit === WEAKER) {
      const count = this.weakerCount ?? 0;
      return html`<div class="message">
        <strong>${this.showWeaker ? "Weaker matches"
          : `${count} weaker ${count === 1 ? "match" : "matches"}`}</strong>
        <span>They match much less well than the results above. Press ↩ to
             ${this.showWeaker ? "fold them away." : "show them."}</span></div>`;
    }
    if (!hit) return html``;            // defensive: no reply backs this selection
    // The copies surface (B0): a hit whose content has more than one copy rides
    // `paths` (the engine's list — own path first) and the server's parallel
    // `path_ids` (a handle per path, index 0 == this hit's media_id). The CURRENT
    // copy is what the picture and the facts show, and what Open/Download act on;
    // for exact duplicates every copy is the same bytes, so the picture looks the
    // same — the paths are the substance. No scroller, no height cap (the
    // bundle-wide pin): the list grows and the PAGE scrolls.
    const grouped = hit.paths && hit.paths.length > 1
      && hit.path_ids && hit.path_ids.length === hit.paths.length ? hit : null;
    const current = grouped && this.copyIndex > 0
      ? { ...hit, media_id: hit.path_ids[this.copyIndex], path: hit.paths[this.copyIndex] }
      : hit;
    return html`${pictureTemplate(current, { broken: this.#broken, markBroken: this.#markBroken })}
      ${factsTemplate(current)}
      ${grouped ? this.#copies(grouped) : null}`;
  }

  #copies(hit) {
    const count = hit.paths.length - 1;
    return html`<div class="copies">
      <div class="copies-title">${count} ${count === 1 ? "copy" : "copies"} —
        the same bytes live at these paths</div>
      <ul class="copies-list">
        ${hit.paths.map((path, index) => html`
          <li class="copy-row ${index === this.copyIndex ? "current" : ""}">
            <button class="copy-pick" type="button"
              aria-pressed=${index === this.copyIndex ? "true" : "false"}
              title=${index === 0
                ? "Best — the engine's top-scoring copy (exact duplicates are byte-identical, so any copy is the same picture)"
                : "Show this copy"}
              @click=${() => { this.copyIndex = index; }}>
              ${index === 0 ? html`<span class="badge best">Best</span>` : null}
              <span class="copy-path">${path}</span>
            </button>
            <a class="button-like" href=${`/api/v1/media/${hit.path_ids[index]}/file`}
               target="_blank" rel="noopener">Open</a>
          </li>`)}
      </ul>
      <p class="note">Open acts on the copy selected above — the picture and the
        details follow it.</p>
    </div>`;
  }
}
if (!customElements.get("digup-preview")) customElements.define("digup-preview", DigupPreview);
