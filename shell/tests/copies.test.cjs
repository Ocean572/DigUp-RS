// Run with node --test shell/tests/*.test.cjs. No browser or model needed.
// The copies surface (B0 UI round, 2026-12-07): a grouped hit's CURRENT copy is what
// the picture, the facts, Open and Show in the file manager act on — the open button
// belongs to the image on screen (the user's law). The pick is DERIVED per render: a
// selection whose rowKey doesn't match always shows the representative (the engine's
// own path first), so no stale state survives a selection change.
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const { test } = require('node:test');
const vm = require('node:vm');

const source = readFileSync(join(__dirname, '../ui/panel.js'), 'utf8');
const slice = (from, to) => source.slice(source.indexOf(from), source.indexOf(to));

/// One grouped photo (the engine's `paths`: own path first, the rest path-sorted)
/// and one ungrouped doc.
const hits = [
  { path: '/data/photos/a.jpg', kind: 'image', segment_id: 7,
    paths: ['/data/photos/a.jpg', '/data/inbox/a (1).jpg', '/data/old/a-backup.jpg'] },
  { path: '/data/notes.txt', kind: 'doc', segment_id: 8 },
];

function panelView() {
  const opened = [];
  const revealed = [];
  const context = vm.createContext({
    render() {},
    openResult: (hit) => { opened.push(hit.path); return Promise.resolve(); },
    invoke: (command, args) => { revealed.push(args.path); return Promise.resolve(); },
    failed: () => {},
  });
  // rowKey + selectedHit + the copies derivation in ONE script, so the functions
  // close over the SAME copyPick binding; the epilogue hands the test a setter for
  // it (a vm script's top-level `let` never reaches a later script — the moments
  // harness's own lesson). openSelected/revealSelected join in a second script and
  // see them as globals (function declarations attach; the closure keeps copyPick).
  vm.runInContext(
    slice('function rowKey(hit)', 'function move(step)')
    + '\n;globalThis.__pick = (key, index) => { copyPick = { key, index }; };',
    context);
  vm.runInContext(slice('function toggleWeaker()', 'function openInWindow'), context);
  context.state = { strong: hits, weaker: [], selection: null };
  return { call: (code) => vm.runInContext(code, context), opened, revealed };
}

test('panel: an ungrouped hit has no copies — currentHit is the hit itself', () => {
  const v = panelView();
  v.call('state.selection = rowKey(state.strong[1])');
  assert.equal(v.call('groupedCopies(selectedHit())'), null, 'no paths, no copies');
  assert.equal(v.call('currentHit(selectedHit()).path'), '/data/notes.txt');
});

test('panel: a grouped hit defaults to the representative (the engine\'s own path first)', () => {
  const v = panelView();
  v.call('state.selection = rowKey(state.strong[0])');
  assert.equal(v.call('groupedCopies(selectedHit()).paths.length'), 3,
    'the grouped hit is recognised');
  assert.equal(v.call('currentHit(selectedHit()).path'), '/data/photos/a.jpg',
    'with no pick, the representative shows');
});

test('panel: picking a copy makes it current — every other field rides along', () => {
  const v = panelView();
  v.call('state.selection = rowKey(state.strong[0])');
  v.call("__pick(rowKey(state.strong[0]), 2)");
  const current = v.call('currentHit(selectedHit())');
  assert.equal(current.path, '/data/old/a-backup.jpg', 'the picked copy is current');
  assert.equal(current.kind, 'image', 'the copy keeps the hit\'s kind');
  assert.equal(current.segment_id, 7, 'the copy keeps the hit\'s segment identity');
  assert.equal(current.paths.length, 3, 'the copies list itself rides along');
});

test('panel: the pick belongs to its hit — a different selection shows its own representative', () => {
  const v = panelView();
  v.call('state.selection = rowKey(state.strong[0])');
  v.call("__pick(rowKey(state.strong[0]), 1)");
  assert.equal(v.call('currentHit(selectedHit()).path'), '/data/inbox/a (1).jpg');
  // The pick's key is the FIRST hit's rowKey; selecting the doc (or any other hit)
  // must not inherit it — the derived currentHit falls back to the representative.
  v.call('state.selection = rowKey(state.strong[1])');
  assert.equal(v.call('currentHit(selectedHit()).path'), '/data/notes.txt',
    'no stale copy state across selections');
  // And back: the pick for the first hit still resolves when it is selected again.
  v.call('state.selection = rowKey(state.strong[0])');
  assert.equal(v.call('currentHit(selectedHit()).path'), '/data/inbox/a (1).jpg',
    'the pick follows its own hit');
});

test('panel: Open and Show in the file manager act on the current copy', () => {
  const v = panelView();
  v.call('state.selection = rowKey(state.strong[0])');
  v.call('openSelected()');
  v.call('revealSelected()');
  assert.deepEqual(v.opened, ['/data/photos/a.jpg'], 'with no pick, the representative opens');
  assert.deepEqual(v.revealed, ['/data/photos/a.jpg']);
  v.call("__pick(rowKey(state.strong[0]), 2)");
  v.call('openSelected()');
  v.call('revealSelected()');
  assert.deepEqual(v.opened, ['/data/photos/a.jpg', '/data/old/a-backup.jpg'],
    'the picked copy opens — the open button belongs to the image on screen');
  assert.deepEqual(v.revealed, ['/data/photos/a.jpg', '/data/old/a-backup.jpg']);
});