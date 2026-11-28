// Run with node --test shell/tests/*.test.cjs. No browser or model needed.
// #117 (2026-11-28) row identity: the engine now answers a standing-out video with up to
// THREE moments — three hit rows sharing ONE path, distinguished by segment_id and loc.
// Keyed on the path alone, the shell's panel and window collapse those rows to one (the
// arrows land on the first, the preview never moves), so the shell rows carry the identity
// the answer itself carries: path + segment + moment (the same row identity the ⑩c suite
// compares hits by, `canonicalize_hits`). A row with no named segment keys on the path
// alone — the keyword/code answers keep the old identity.
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const { test } = require('node:test');
const vm = require('node:vm');

const source = (view) => readFileSync(join(__dirname, '../ui', `${view}.js`), 'utf8');
const slice = (text, from, to) => text.slice(text.indexOf(from), text.indexOf(to));

/// The three moments of one clip, as the engine spells them: same path, distinct rows.
const clipHits = [
  { path: '/data/clips/ride.mp4', kind: 'video', segment: 'frame', segment_id: 41, loc: 1.0, loc_end: 20.0 },
  { path: '/data/clips/ride.mp4', kind: 'video', segment: 'frame', segment_id: 42, loc: 20.0, loc_end: 31.0 },
  { path: '/data/clips/ride.mp4', kind: 'video', segment: 'frame', segment_id: 43, loc: 31.0, loc_end: 46.0 },
];

function panelView() {
  const text = source('panel');
  const context = vm.createContext({
    render() {}, ROWS_PER_GROUP: 6, WEAKER: '\u0000weaker',
    FIELD_HEIGHT: 56, PANEL_HEIGHT: 480, BIG_HEIGHT: 640,
  });
  // `const` at a vm-script top does not attach to the context's global — hand the state
  // over as the object literal the slice declares (its fields are the script's own defaults).
  const at = text.indexOf('const state = {');
  const lit = text.slice(at, text.indexOf('let debugPending'));
  const stateBody = lit.slice('const state = '.length, lit.lastIndexOf('};') + 1);
  context.state = vm.runInContext(`(${stateBody})`, context);
  vm.runInContext(slice(text, 'function rowIDs()', 'function toggleWeaker()'), context);
  return {
    call(code) { return vm.runInContext(code, context); },
    context,
  };
}

function windowView() {
  const text = source('window');
  const items = [];
  const $content = {
    querySelectorAll: (sel) => (sel === '[data-key]' ? items : []),
    querySelector: () => null,
  };
  const context = vm.createContext({
    $content, renderSide() {}, renderBig() {}, $big: { hidden: true },
    state: { ranked: [], weaker: [], showWeaker: false, selection: null },
  });
  vm.runInContext(slice(text, 'function rows()', '// MARK: Drawing'), context);
  vm.runInContext(slice(text, 'function select(key)', 'function columns()'), context);
  vm.runInContext(slice(text, 'function columns()', 'function open(hit)'), context);
  return { call(code) { return vm.runInContext(code, context); }, context, items };
}

test('panel: three moments of one clip are three rows, not one', () => {
  const v = panelView();
  v.call(`
    state.strong = ${JSON.stringify(clipHits)};
    state.groups = [{ title: 'Video', rows: state.strong }];
  `);
  const ids = [...v.call('rowIDs()')];   // the vm's Array is not the test realm's — copy it
  assert.equal(ids.length, 3, 'each moment is its own row id');
  assert.equal(new Set(ids).size, 3, 'the row ids of one clip are distinct');
  assert.ok(ids.every((id) => id.startsWith('/data/clips/ride.mp4#')), `the key is the file plus its moment: ${ids}`);

  // The selection resolves per moment: the arrows walk the moments in order.
  assert.equal(v.call('selectedHit()'), null, 'nothing selected yet');
  v.call('state.selection = rowIDs()[1]');
  assert.equal(v.call('selectedHit().loc'), 20.0, 'the middle moment is the middle row');
  v.call('state.selection = rowIDs()[2]');
  assert.equal(v.call('selectedHit().segment_id'), 43, 'the last moment is the last row');
});

test('panel: a row with no named segment keeps the path identity', () => {
  const v = panelView();
  v.call(`state.strong = [{ path: '/data/notes.txt', kind: 'doc', excerpt: 'a «note»' }];
          state.groups = [{ title: 'Documents', rows: state.strong }];`);
  assert.deepEqual([...v.call('rowIDs()')], ['/data/notes.txt'], 'keyword answers key on the path');
  v.call('state.selection = rowIDs()[0]');
  assert.equal(v.call("selectedHit().path"), '/data/notes.txt');
});

test('window: one file, three moments — the grid marks the row you picked', () => {
  const v = windowView();
  v.call(`state.ranked = ${JSON.stringify(clipHits)};`);
  const keys = v.call('rows().map(rowKey)');
  assert.equal(new Set(keys).size, 3, 'three moments, three row keys');

  // `select` marks exactly the picked row — the two siblings keep their place. The stub
  // marks the ITEM (the real toggle is `classList.toggle(name, on)`, called on the classList).
  const items = v.items;
  const stubRow = (code) => {
    const item = { dataset: { key: v.call(code), path: '/data/clips/ride.mp4' }, marked: false };
    item.classList = { toggle(name, on) { item.marked = on; } };
    return item;
  };
  items.push(stubRow('rowKey(state.ranked[0])'), stubRow('rowKey(state.ranked[1])'),
             stubRow('rowKey(state.ranked[2])'));
  v.call('select(rowKey(state.ranked[2]))');
  assert.deepEqual(items.map((item) => item.marked), [false, false, true],
    'the selection marks the picked moment, not the file');
  assert.equal(v.call('selectedHit().segment_id'), 43);

  // The arrows move moment by moment.
  v.call('move(-1)');
  assert.equal(v.call('selectedHit().loc'), 20.0, 'one step is one moment');
});

test('window: a stale selection falls back to the first row', () => {
  const v = windowView();
  v.call(`state.ranked = ${JSON.stringify(clipHits.slice(0, 2))};
          state.selection = rowKey(state.ranked[1]);`);
  assert.equal(v.call('selectedHit().segment_id'), 42, 'a live selection resolves');
  v.call('state.ranked = [];');
  assert.equal(v.call('selectedHit()'), null, 'with no rows there is no hit');
});
