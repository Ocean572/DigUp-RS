// Run with node --test shell/tests/*.test.cjs. No browser or model needed.
// The Settings window's MCP row (shell/ui/settings.js + mcp.rs): the row states what the shell can
// check (Claude Desktop's file, our one key in it, the project folder whose `.mcp.json` carries our
// line), the Copy button puts the engine's entry on the native clipboard, and the writers re-read
// the facts they just wrote. The row's law is the thin-client one: a checkbox that cannot work says
// why, and the route that needs no install (the copied block) is named next to it.
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const { test } = require('node:test');
const vm = require('node:vm');

const source = readFileSync(join(__dirname, '../ui', 'settings.js'), 'utf8');

function mcpRow(info) {
  const asked = [];
  const nodes = {};
  const context = vm.createContext({
    $: (id) => (nodes[id] ??= { id, textContent: '', hidden: false, disabled: false, checked: false, onclick: null }),
    invoke: async (command, args) => {
      asked.push({ command, args: args === undefined ? null : { ...args } });
      if (command === 'mcp_config') return Promise.resolve('{ "mcpServers": { "digup": { "command": "/helper/digup", "args": ["mcp", "/photos"] } } }');
      if (command === 'settings_info') return Promise.resolve(info);
      if (command === 'mcp_add_project') return Promise.resolve('/proj');
      return Promise.resolve({});
    },
    fail: (error) => { context.problems.push(String(error)); },
    info,
    problems: [],
    // The fake records the timer without running it, so a test can read what the button promised
    // and fire it by hand to see the label go back.
    setTimeout: (fn, ms) => { context.timers.push({ ms, fn }); },
    timers: [],
  });
  const region = source.slice(source.indexOf('function renderMcp()'), source.indexOf('/// Updates: the daily check'));
  vm.runInContext(region, context);
  return { context, nodes, asked };
}

const settle = async () => { for (let i = 0; i < 16; i++) await Promise.resolve(); };

test('the row names the file, our key in it, and the route that needs no install', () => {
  const { context, nodes } = mcpRow({ mcpClaudeEntry: true, mcpClaudeFile: '/cfg/claude_desktop_config.json', mcpProject: '' });
  context.renderMcp();
  assert.match(nodes['mcp-claude-state'].textContent, /^Added — \/cfg\/claude_desktop_config\.json\./);
  assert.equal(nodes['mcp-remove'].hidden, true, 'no project written: nothing to remove');
  assert.match(nodes['mcp-project-state'].textContent, /Writes our line into a folder's \.mcp\.json/);

  const written = mcpRow({ mcpClaudeEntry: false, mcpClaudeFile: '/cfg/c.json', mcpProject: '/proj' });
  written.context.renderMcp();
  assert.match(written.nodes['mcp-claude-state'].textContent, /^Not added — \/cfg\/c\.json\./);
  assert.match(written.nodes['mcp-project-state'].textContent, /Our line is in \/proj\/\.mcp\.json/);
  assert.equal(written.nodes['mcp-remove'].hidden, false, 'a project written: the entry can come back out');
});

test('no Claude folder is said plainly, next to the route that needs no install', () => {
  const { context, nodes } = mcpRow({ mcpClaude: false, mcpClaudeEntry: false, mcpClaudeFile: null, mcpProject: '' });
  context.renderMcp();
  assert.match(nodes['mcp-claude-state'].textContent, /Claude Desktop is not installed here/);
  assert.match(nodes['mcp-claude-state'].textContent, /needs nothing installed/);
});

test('Copy takes the engine entry to the native clipboard and says so', async () => {
  const { context, nodes, asked } = mcpRow({ mcpClaudeEntry: false, mcpClaudeFile: '/cfg/c.json', mcpProject: '' });
  nodes['mcp-copy'].onclick();
  await settle();
  assert.deepEqual(asked.map((a) => a.command), ['mcp_config', 'copy_text']);
  assert.match(asked[1].args.text, /"mcpServers"[\s\S]*"mcp", "\/photos"/, 'the entry names the verb and the folders');
  assert.equal(nodes['mcp-copy'].textContent, 'Copied ✓');
  assert.deepEqual(context.timers.map((t) => t.ms), [2500], 'the label goes back on a timer');
  context.timers[0].fn();
  assert.equal(nodes['mcp-copy'].textContent, 'Copy the MCP config', "the label is the button's own name again");
});

test('the writers re-read the facts after the file is written', async () => {
  const { context, nodes, asked } = mcpRow({ mcpClaudeEntry: false, mcpClaudeFile: '/cfg/c.json', mcpProject: '/proj' });
  nodes['mcp-write'].onclick();
  await settle();
  assert.deepEqual(asked.map((a) => a.command), ['mcp_add_project', 'settings_info']);
  assert.equal(nodes['mcp-write'].disabled, false, 'the button is live again either way');
  assert.match(nodes['mcp-project-state'].textContent, /Our line is in \/proj\/\.mcp\.json/);

  nodes['mcp-remove'].onclick();
  await settle();
  assert.deepEqual(asked.map((a) => a.command).slice(-2), ['mcp_remove_project', 'settings_info']);
});

test('a refused write is named and the row keeps its facts', async () => {
  const { context, nodes, asked } = mcpRow({ mcpClaudeEntry: false, mcpClaudeFile: null, mcpProject: '' });
  context.invoke = async (command) => {
    asked.push({ command, args: null });
    return Promise.reject(new Error('that folder is not on this computer'));
  };
  nodes['mcp-write'].onclick();
  await settle();
  assert.deepEqual(asked.map((a) => a.command), ['mcp_add_project'], 'the refusal stops the refresh: nothing was written');
  assert.deepEqual(context.problems, ['Error: that folder is not on this computer']);
  assert.equal(nodes['mcp-write'].disabled, false);
});
