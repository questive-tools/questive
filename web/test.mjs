// Checks that qvc.wasm and qvc give the same game files and diagnostics, for
// every tutorial game and example, and for programs with errors.
//
//   node web/test.mjs QVC QVC_WASM
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import test, { after } from 'node:test';
import { compile } from './qvc.js';

const [qvc, wasm] = process.argv.slice(2).map(path => resolve(path));
const module = await WebAssembly.compile(readFileSync(wasm));
const docs = join(import.meta.dirname, '..', 'docs');
const tmp = mkdtempSync(join(tmpdir(), 'questive-web-'));
after(() => rmSync(tmp, { recursive: true }));

function read(dir, prefix = '') {
  const files = {};
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) Object.assign(files, read(path, `${prefix}${name}/`));
    else files[prefix + name] = new Uint8Array(readFileSync(path));
  }
  return files;
}

let count = 0;

// The main source files in a project whose games are each in a directory of a
// section, as in docs. They are the ones at the top level of the game, as
// questive.wdlabs.com and CI have it, but not any which the game imports.
function mains(files) {
  const sources = Object.keys(files).filter(path => path.endsWith('.qv'));
  const directory = path => path.split('/').slice(0, 2).join('/');
  const imported = new Set(sources.flatMap(path =>
    // An import is relative to the main file, wherever it is written.
    [...new TextDecoder().decode(files[path]).matchAll(/^\s*use\s+([\w\s:]+);/gm)]
      .map(([, name]) => `${directory(path)}/${name.replace(/\s/g, '').replaceAll('::', '/')}.qv`)));
  return sources.filter(path => path.split('/').length === 3 && !imported.has(path));
}

// The system's words for a missing file are not the web compiler's.
const missing = text => text.replace(/(No such file or directory|Not a directory) \(os error \d+\)|there is no such (file|directory)/g, 'MISSING');

// Compiles the project in dir with both, and returns the result.
async function same(dir, main) {
  const out = join(tmp, `out${count++}`);
  const native = spawnSync(qvc, [basename(main), '-o', out], { cwd: join(dir, dirname(main)), encoding: 'utf8' });
  assert.ifError(native.error);
  const web = await compile(module, main, read(dir));
  assert.equal(missing(web.diagnostics), missing(native.stderr));
  assert.deepEqual(web.files, native.status === 0 ? read(out) : null);
  return web;
}

test('imports nothing', () => assert.deepEqual(WebAssembly.Module.imports(module), []));

const project = join(tmp, 'project');
for (const section of ['tutorial', 'examples']) cpSync(join(docs, section), join(project, section), { recursive: true });
const games = mains(read(project));
for (const section of ['tutorial', 'examples']) {
  for (const name of readdirSync(join(project, section), { withFileTypes: true }).filter(entry => entry.isDirectory()).map(entry => entry.name)) {
    assert(games.some(game => game.startsWith(`${section}/${name}/`)), `${section}/${name} has a game`);
  }
}
for (const game of games) {
  test(game, async () => assert((await same(project, game)).files));
}

const hello = readFileSync(join(docs, 'tutorial/01-hello-world/hello.qv'), 'utf8');
const inHello = code => `var $a = 0;\n${hello.trimEnd().replace(/\}$/, '')}    on key(F2) {\n${code}\n    }\n}\n`;
const ifs = n => inHello('if $a == 1 {\n'.repeat(n) + 'print("x");\n' + '}\n'.repeat(n));
const elses = n => inHello('if $a == 1 { print("x"); }' + ' else if $a == 2 { print("y"); }'.repeat(n));
const sums = n => inHello(`$a = ${Array(n).fill('$a').join(' + ')};`);

// Browsers have small stacks, so the deepest programs are here too.
for (const [name, source, compiles] of [
  ['syntax error', `${hello}room`, false],
  ['unknown name', hello.replace('hello;', 'nowhere;'), false],
  ['not ASCII', `// é\n\tvar $é = 0;\n${hello}`, false],
  ['empty', '', false],
  ['nested', ifs(60), true],
  ['nested too deeply', ifs(30000), false],
  ['many branches', elses(3000), true],
  ['too many branches', elses(30000), false],
  ['long expression', sums(60), true],
  ['too long an expression', sums(30000), false],
]) {
  test(name, async () => assert.equal((await same(write({ 'main.qv': source }), 'main.qv')).files !== null, compiles));
}

// Writes a project, and returns its directory.
function write(files) {
  const dir = join(tmp, `project${count++}`);
  for (const [path, data] of Object.entries(files)) {
    mkdirSync(join(dir, dirname(path)), { recursive: true });
    writeFileSync(join(dir, path), data);
  }
  return dir;
}

test('several files', async () => {
  const dir = write({
    'examples/several/main.qv': `use helper;\nuse world::more;\n${hello}`,
    'examples/several/helper.qv': 'let $one = 1;\n',
    'examples/several/world/more.qv': 'use helper;\nvar $more = $one;\n',
    'examples/several/other.qv': hello,
  });
  const found = mains(read(dir));
  assert.deepEqual(found.sort(), ['examples/several/main.qv', 'examples/several/other.qv']);
  for (const main of found) assert((await same(dir, main)).files);
});

const picture = file => `${hello}\npicture p {\n    file = "${file}";\n}\n`;
const view = directory => `${hello}\nview v {\n    directory = "${directory}";\n}\n`;
const beach = readFileSync(join(docs, 'examples/lighthouse-keeper/art/beach.agp'));
const gull = read(join(docs, 'examples/the-squall/art/gull'));
const inDirectory = (directory, files) => Object.fromEntries(Object.entries(files).map(([path, data]) => [`${directory}/${path}`, data]));

for (const [name, main, files, compiles] of [
  ['frames in the root', 'main.qv', { 'main.qv': view('.'), ...gull }, true],
  ['frames in the root, from below', 'game/main.qv', { 'game/main.qv': view('..'), ...gull }, true],
  ['frames in a directory', 'main.qv', { 'main.qv': view('gull/'), ...inDirectory('gull', gull) }, true],
  ['frames in no directory', 'main.qv', { 'main.qv': view('gull/') }, false],
  ['picture', 'main.qv', { 'main.qv': picture('beach.agp'), 'beach.agp': beach }, true],
  ['picture through a directory', 'main.qv', { 'main.qv': picture('art/../beach.agp'), 'beach.agp': beach, 'art/x': '' }, true],
  ['picture through no directory', 'main.qv', { 'main.qv': picture('missing/../beach.agp'), 'beach.agp': beach }, false],
  ['picture through a file', 'main.qv', { 'main.qv': picture('main.qv/../beach.agp'), 'beach.agp': beach }, false],
  ['missing import', 'main.qv', { 'main.qv': `use other;\n${hello}` }, false],
  ['picture too large', 'main.qv', { 'main.qv': picture('beach.agp'), 'beach.agp': new Uint8Array(3 << 20) }, false],
  ['frame too large', 'main.qv', { 'main.qv': view('gull/'), ...inDirectory('gull', Object.fromEntries(Object.keys(gull).map(path => [path, new Uint8Array(3 << 20)]))) }, false],
  // more than a page could have in memory, if each were copied whole
  ['large picture declared many times', 'main.qv', {
    'main.qv': hello + Array.from({ length: 200 }, (_, i) => `\npicture p${i} {\n    file = "beach.agp";\n}\n`).join(''), 'beach.agp': new Uint8Array(32 << 20),
  }, false],
]) {
  test(name, async () => assert.equal((await same(write(files), main)).files !== null, compiles));
}
