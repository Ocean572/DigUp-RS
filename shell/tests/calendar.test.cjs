// Run with node --test shell/tests/*.test.cjs. No browser or model needed.
// The Calendar filter (round thirteen, 2026-12-01, docs/implementation/METADATA.md §3–§4): the
// window's fields as the verb takes them, the chip's words, the panel's shape and its two acts.
// The POOL law is the engine's — the UI sends the dates the human picked and relays the answer, so
// what is pinned here is that the fields ride spelled as dates, that an unset edge is left out
// (an empty string is a date the engine cannot name), and that the window leaves the code side and
// the reference search alone.
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const { test } = require('node:test');
const vm = require('node:vm');

const source = readFileSync(join(__dirname, '../ui', 'window.js'), 'utf8');
const css = readFileSync(join(__dirname, '../ui', 'window.css'), 'utf8');

// The vm context has its own Object.prototype (cross-realm): assert/strict compares prototypes,
// so plain values travel home through JSON before they are compared.
const plain = (value) => JSON.parse(JSON.stringify(value));

function calendarView(taken) {
  const acts = [];
  // The panel's real home: #content, the photos' paint layer (the anchored-panel law).
  const content = {
    children: [], style: {}, clientWidth: 900, scrollTop: 0,
    append(...kids) { this.children.push(...kids); },
    getBoundingClientRect: () => ({ left: 0, top: 0, bottom: 0 }),
  };
  const button = { getBoundingClientRect: () => ({ width: 120, left: 10, bottom: 30, top: 10 }) };
  const context = vm.createContext({
    state: { taken: taken ?? null },
    run() { acts.push('run'); },
    $content: content,
    document: { addEventListener() {}, removeEventListener() {} },
    setTimeout: (fn) => fn(),
    flushThumbs() {},
    element(tag, className, text) {
      const node = {
        tag, className, text: text ?? '', children: [], attrs: {}, style: {},
        append(...kids) { this.children.push(...kids); },
        setAttribute(key, value) { this.attrs[key] = value; },
        contains() { return false; },
        remove() {},
      };
      return node;
    },
  });
  const start = source.indexOf('function takenFields(');
  const end = source.indexOf('/// Every result shown, in order');
  assert.ok(start > 0 && end > start, 'the Calendar region is in window.js');
  vm.runInContext(source.slice(start, end), context);
  return { context, acts, content, button };
}

/// Every node of a panel, depth-first (the stub's own shape: `children`).
function walk(node) {
  return [node, ...node.children.flatMap((kid) => walk(kid))];
}

const named = (menu, className) => walk(menu).filter((node) => node.className === className);

test('the window rides the verb as spelled dates, and an unset edge is left out', () => {
  const { context } = calendarView({ from: '2022-01-01', to: '2022-12-31' });
  assert.deepEqual(plain(context.takenFields(false)), { after: '2022-01-01', before: '2022-12-31' });

  const { context: since } = calendarView({ from: '2024-03-05', to: null });
  assert.deepEqual(plain(since.takenFields(false)), { after: '2024-03-05' }, 'a "since" search');
  const { context: until } = calendarView({ from: null, to: '2024-03-05' });
  assert.deepEqual(plain(until.takenFields(false)), { before: '2024-03-05' }, 'an "until" search');

  const { context: any } = calendarView(null);
  assert.deepEqual(plain(any.takenFields(false)), {}, 'no window is the field-less verb');
  const { context: code } = calendarView({ from: '2022-01-01', to: '2022-12-31' });
  assert.deepEqual(plain(code.takenFields(true)), {}, 'code files have no capture date');
  const { context: empty } = calendarView({ from: '', to: '' });
  assert.deepEqual(plain(empty.takenFields(false)), {}, 'an empty string is not a date the engine can name');
});

test('the chip says the window in the fewest words that name both edges', () => {
  const { context } = calendarView(null);
  assert.equal(context.takenLabel(null), 'Calendar: any time');
  assert.equal(context.takenLabel({ from: null, to: null }), 'Calendar: any time');
  assert.equal(context.takenLabel({ from: '2022-01-01', to: '2022-12-31' }), '2022.01.01 → 2022.12.31');
  assert.equal(context.takenLabel({ from: '2022-01-01', to: null }), 'from 2022.01.01');
  assert.equal(context.takenLabel({ from: null, to: '2022-12-31' }), 'until 2022.12.31');
});

test('the quick ranges are real days, first edge first', () => {
  const { context } = calendarView(null);
  const presets = plain(context.takenPresets());
  assert.equal(presets.length, 5);
  for (const preset of presets) {
    assert.match(preset.from, /^\d{4}-\d{2}-\d{2}$/, `${preset.label} starts on a date`);
    assert.match(preset.to, /^\d{4}-\d{2}-\d{2}$/, `${preset.label} ends on a date`);
    assert.ok(preset.from <= preset.to, `${preset.label}: the window holds at least its first day`);
    assert.ok(preset.label.length > 0);
  }
});

test('picking a window re-runs the search, and the same window is no act at all', () => {
  const { context, acts } = calendarView(null);
  context.setTaken({ from: '2022-01-01', to: '2022-12-31' });
  assert.deepEqual(plain(context.state.taken), { from: '2022-01-01', to: '2022-12-31' });
  assert.deepEqual(acts, ['run'], 'the search re-runs pooled');
  context.setTaken({ from: '2022-01-01', to: '2022-12-31' });
  assert.deepEqual(acts, ['run'], 'the same window asks nothing');
  context.setTaken(null);
  assert.equal(context.state.taken, null);
  assert.equal(acts.length, 2, 'clearing is an act');
});

test('the panel is two dates, the quick ranges, and its two acts', () => {
  const { context, acts, content, button } = calendarView({ from: '2022-01-01', to: '2022-12-31' });
  context.openCalendarMenu(button);
  assert.equal(content.children.length, 1, 'one anchored panel, the People dropdown’s shape');
  const menu = content.children[0];
  assert.equal(menu.className, 'dropdown-menu calendar-menu');
  const dates = walk(menu).filter((node) => node.tag === 'input');
  assert.equal(dates.length, 2, 'From and To');
  assert.deepEqual(dates.map((node) => node.type), ['date', 'date']);
  assert.deepEqual(dates.map((node) => node.value), ['2022-01-01', '2022-12-31'],
    'the panel opens on the window the chip shows');
  assert.equal(named(menu, 'calendar-preset').length, 5);
  const buttons = walk(menu).filter((node) => node.className.split(' ').includes('calendar-act'));
  assert.deepEqual(buttons.map((node) => node.text), ['Apply', 'Any time']);
  assert.equal(acts.length, 0, 'opening the panel asks nothing');

  // Apply sends the dates as they stand in the fields.
  dates[0].value = '2021-05-05';
  dates[1].value = '';
  named(menu, 'calendar-act apply')[0].onclick();
  assert.deepEqual(plain(context.state.taken), { from: '2021-05-05', to: null });
  assert.deepEqual(acts, ['run']);

  // A quick range applies at once, and "Any time" clears the pool.
  const { context: fresh, acts: freshActs, content: freshContent, button: freshButton } = calendarView(null);
  fresh.openCalendarMenu(freshButton);
  named(freshContent.children[0], 'calendar-preset')[0].onclick();
  assert.ok(/^\d{4}-\d{2}-\d{2}$/.test(fresh.state.taken.from), 'Today applies its day');
  assert.deepEqual(freshActs, ['run']);
  named(freshContent.children[0], 'calendar-act clear')[0].onclick();
  assert.equal(fresh.state.taken, null);
  assert.equal(freshActs.length, 2);
});

test('the panel carries no scroller and no height cap (the panel law)', () => {
  const at = css.indexOf('.calendar-menu {');
  assert.ok(at > 0, '.calendar-menu is styled');
  const block = css.slice(at, at + 1200);
  for (const banned of ['overflow', 'max-height']) {
    assert.ok(!block.includes(banned), `no ${banned} on the Calendar panel`);
  }
});

test('the Calendar control sits right of the People dropdown and leaves the code bar', () => {
  const people = source.indexOf('if (state.people.length && !code) {');
  const calendar = source.indexOf('"chip dropdown-chip calendar-chip"');
  const code = source.indexOf('if (state.info.hasCode) {');
  assert.ok(people > 0 && calendar > people && code > calendar,
    'the order on the bar: kinds, People, Calendar, Code');
  const bar = source.slice(people, code);
  assert.ok(bar.includes('if (!code) {'), 'the Calendar chip is a files-side control');
  assert.ok(source.includes('...takenFields(code)'), 'the search asks with the window, code excluded');
  assert.ok(source.includes('state.takenFrom = null;'), 'the window marker resets with each answer');
  // The status line says which window the z’s belong to, in the engine’s own words.
  assert.ok(source.includes('Taken ${state.takenFrom.from_day} → ${state.takenFrom.to_day}'));
  assert.ok(source.includes('takenFrom: shown.taken_from ?? null'));
});
