// Run with node --test shell/tests/*.test.cjs. No browser or model needed.
// The People tab's crop geometry and crop painting (shell/ui/faces.js): the same numbers the
// server UI pins (server/ui/src/components/digup-people.test.js — box [10,10,60,60] in a 200×100
// photo), the clamps, the width-0 fallback, and the scale-cancelling style values (FACES.md's crop
// law: `/render` scales the photo by pixels/max(W,H), the box rides source pixels, and the
// box→photo ratios cancel the scale exactly — the window is shown by enlarging W/cw and offsetting
// −cx0/cw, −cy0/ch. Pure geometry over relayed rows: no crop verbs, no invented numbers).
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const { test } = require('node:test');
const vm = require('node:vm');

const source = readFileSync(join(__dirname, '../ui', 'faces.js'), 'utf8');

function peopleView() {
  const asked = [];
  const context = vm.createContext({
    element(tag, className) {
      return {
        tag, className, style: {}, children: [], attrs: {},
        append(...kids) { this.children.push(...kids); },
        setAttribute(key, value) { this.attrs[key] = value; },
      };
    },
    fAsk(request) {
      asked.push({ ...request });
      return Promise.resolve({ image: `/index/previews/render-${asked.length}.jpg` });
    },
    fURL: (path) => `asset://${path}`,
  });
  // The pure region: crop geometry + the render seam + the crop painter (faces.js MARKs).
  vm.runInContext(source.slice(source.indexOf('function cropGeometry('), source.indexOf('// MARK: relay')), context);
  return { context, asked };
}

const settle = async () => { for (let i = 0; i < 5; i++) await Promise.resolve(); };

// The vm context has its own Object.prototype (cross-realm): assert/strict compares prototypes,
// so plain values travel home through JSON before they are compared.
const plain = (value) => JSON.parse(JSON.stringify(value));

// The server suite's COVER row (digup-people.test.js): box [10,10,60,60] in a 200×100 photo, the
// shoulders padding hitting the photo's bottom edge — cw 82.5 × ch 100, offsets 0.
const COVER = { id: 1, path: '/p/a.jpg', box: [10, 10, 60, 60], width: 200, height: 100 };
// A pre-schema-3 row: no map (width 0) — the crop window cannot exist, the whole-photo shows.
const PLAIN = { id: 2, path: '/p/b.jpg', box: [10, 10, 60, 60], width: 0, height: 0 };

test('the crop window is the engine’s box, padded and clamped to the photo (the server’s pinned numbers)', () => {
  const { context } = peopleView();
  assert.deepEqual(plain(context.cropGeometry(COVER)), { cw: 82.5, ch: 100, cx0: 0, cy0: 0, W: 200 });
  assert.equal(context.cropGeometry(PLAIN), null);
  assert.equal(context.cropGeometry({ ...COVER, box: [60, 10, 60, 60] }), null);   // x1 == x0: no window
  assert.equal(context.cropGeometry({ ...COVER, height: 0 }), null);
  // A face at the photo's edge: the padding clamps to the photo's own pixels, never past them.
  assert.deepEqual(plain(context.cropGeometry({ ...COVER, box: [170, 40, 190, 80] })), { cw: 38, ch: 84, cx0: 161, cy0: 16, W: 200 });
});

test('faceCrop asks the helper’s own render verb and paints the scale-cancelling style', async () => {
  const { context, asked } = peopleView();
  const box = context.faceCrop(COVER);
  await settle();
  assert.deepEqual(asked[0], { op: 'render', path: '/p/a.jpg', kind: 'image', loc: null, pixels: 512 });
  assert.equal(box.style.aspectRatio, '82.5 / 100');
  const img = box.children[0];
  assert.ok(img.src.startsWith('asset://'), img.src);
  assert.equal(img.style.width, `calc(100% * ${200 / 82.5})`);
  assert.equal(img.style.left, 'calc(-100% * 0)');
  assert.equal(img.style.top, 'calc(-100% * 0)');
});

test('a row without a map shows the whole photo — the fallback the server panel pins', async () => {
  const { context } = peopleView();
  const box = context.faceCrop(PLAIN);
  await settle();
  const img = box.children[0];
  assert.equal(img.className, 'plain');
  assert.equal(box.style.aspectRatio, undefined);
});

// MARK: the consent gate (measured 2026-12-01 on macOS: `Accept` never became clickable)
//
// `peopleGateView` (shell/ui/faces.js) gates the acceptance: `accept.disabled = !People.ack ||
// tiers.length === 0`, `tiers` = the packs the shell reports present, minus the detector. The
// presence facts come from the shell's `faces::models_folder` (shell/src-tauri/src/faces.rs:199),
// whose default must be the engine's `ModelFiles::installed()` — that law is pinned Rust-side by
// `models_folder_law_tests` (shell/src-tauri/src/main.rs): on a Mac the shell read the Linux
// spelling of the folder, so a completed pack download left every badge "not installed", the tier
// picker empty, and `Accept` shut with no reason on screen. Pinned here: the gate's own shape —
// closed WITH A REASON when no embedder is installed, open when the box is checked and one is.
const gateView = (models, ack = false) => {
  const context = vm.createContext({
    DETECTOR: 'scrfd_10g_bnkps.onnx',
    DEFAULT_EMBEDDER: 'w600k_mbf.onnx',
    People: { models, ack, embModel: null, download: null, error: null },
    element(tag, className, text) {
      return {
        tag, className, textContent: text || '', children: [], style: {}, handlers: {},
        title: '', disabled: false, value: '', selected: false,
        append(...kids) { this.children.push(...kids); },
        replaceChildren(...kids) { this.children = [...kids]; },
        addEventListener(kind, handler) { this.handlers[kind] = handler; },
      };
    },
    peopleAccept() {}, peopleRender() {}, fInvoke: () => Promise.resolve({}),
    $: () => ({ hidden: true, textContent: '' }),
    document: { createTextNode: (text) => ({ text }) },
  });
  // The gate region (peopleFacts → paintDownloadLine) plus the download act itself: the act is
  // what carries the chosen tier to the bridge, so it is in the tested region.
  const gateStart = source.indexOf('function peopleFacts(');
  vm.runInContext(
    source.slice(gateStart, source.indexOf('function peopleDownloadLine(')),
    context,
  );
  const actStart = source.indexOf('async function peopleDownload(');
  vm.runInContext(source.slice(actStart, source.indexOf('\n}\n', actStart) + 3), context);
  const view = context.peopleGateView();
  const hits = [];
  const walk = (node) => { hits.push(node); (node.children || []).forEach(walk); };
  walk(view);
  return {
    context,
    view,
    box: hits.find((n) => n.tag === 'input'),
    accept: hits.find((n) => n.tag === 'button' && n.className === 'primary'),
    download: hits.find((n) => n.tag === 'button' && n.className === ''),
    select: hits.find((n) => n.tag === 'select'),
    notes: hits.filter((n) => n.tag === 'p').map((n) => n.textContent).join('\n'),
  };
};

const TIER_NAMES = [
  'w600k_mbf.onnx',
  'w600k_r50.onnx',
  'adaface_ir_18.onnx',
  'adaface_ir_50.onnx',
  'adaface_ir_101.onnx',
];

// The six pins as the shell's `faces_status` reports them: the detector + the five embedders,
// each with the presence fact (`faces.rs::status` reads the models folder — the folder law is
// `default_models_folder` in main.rs).
const PACKS = (present) => [
  { name: 'scrfd_10g_bnkps.onnx', present: present.detector === true },
  ...TIER_NAMES.map((name) => ({ name, present: (present.tiers || []).includes(name) })),
];

test('nothing installed: every tier is pickable, the download names the chosen tier, Accept says why', () => {
  const { box, accept, download, select, notes, context } = gateView(PACKS({}));
  assert.deepEqual(
    select.children.map((o) => o.textContent),
    TIER_NAMES.map((n) => `${n} — not installed`),
    'the picker lists every embedder pin, installed or not: the pick names the download',
  );
  assert.equal(select.children.map((o) => o.value).includes('scrfd_10g_bnkps.onnx'), false, 'the detector is not a tier option');
  assert.equal(context.People.embModel, 'w600k_mbf.onnx', "the default pick is the record's default tier");
  assert.equal(download.textContent, 'Download w600k_mbf.onnx…', 'the button says what it fetches');
  assert.equal(accept.disabled, true, 'nothing installed: Accept closed at render');
  box.checked = true;
  box.handlers.change();
  assert.equal(accept.disabled, true, 'the checkbox alone cannot open it: the record names a tier with no weights behind it');
  assert.match(accept.title, /Accept opens once w600k_mbf.onnx is downloaded/);
  assert.match(notes, /Nothing is installed yet/);
});

test('the picker choice moves the download, and Accept opens only for the tier CHOSEN', () => {
  const picked = gateView(PACKS({ detector: true, tiers: ['adaface_ir_18.onnx'] }), true);
  assert.equal(picked.accept.disabled, true, 'the installed tier is not the chosen one: the record would name weights that are not there');
  assert.match(picked.accept.title, /Accept opens once w600k_mbf.onnx is downloaded/);

  picked.select.value = 'adaface_ir_18.onnx';
  picked.select.handlers.change();
  assert.equal(picked.context.People.embModel, 'adaface_ir_18.onnx', 'the pick rides the panel state');

  const open = gateView(PACKS({ detector: true, tiers: ['w600k_mbf.onnx'] }), true);
  assert.equal(open.accept.disabled, false, 'ack + the chosen tier on disk: the record can name a real tier');
  assert.equal(open.accept.title, 'Record the acceptance and open the People tab');
  open.box.checked = false;
  open.box.handlers.change();
  assert.equal(open.accept.disabled, true, 'un-checking closes it again');
});

test('the download act carries the chosen tier to the bridge', async () => {
  const asked = [];
  const { context } = gateView(PACKS({}));
  context.fInvoke = (command, args) => { asked.push({ command, args }); return Promise.resolve({}); };
  context.peopleDownload();
  await settle();
  assert.deepEqual(plain(asked[0]), { command: 'faces_download', args: { embModel: 'w600k_mbf.onnx' } });
});
