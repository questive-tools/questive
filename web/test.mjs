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

// Compiles the project in dir with both, and returns the result.
async function same(dir, main) {
  const out = join(tmp, `out${count++}`);
  const native = spawnSync(qvc, [basename(main), '-o', out], { cwd: join(dir, dirname(main)), encoding: 'utf8' });
  assert.ifError(native.error);
  const web = await compile(module, main, read(dir));
  assert.equal(web.diagnostics, native.stderr);
  assert.deepEqual(web.files, native.status === 0 ? read(out) : null);
  return web;
}

test('imports nothing', () => assert.deepEqual(WebAssembly.Module.imports(module), []));

const project = join(tmp, 'project');
for (const section of ['tutorial', 'examples']) cpSync(join(docs, section), join(project, section), { recursive: true });
const games = Object.keys(read(project)).filter(path => /^[^/]+\/[^/]+\/[^/]+\.qv$/.test(path));
assert(games.length > 0);
for (const game of games) {
  test(game, async () => assert((await same(project, game)).files));
}

const hello = readFileSync(join(docs, 'tutorial/01-hello-world/hello.qv'), 'utf8');
const inHello = code => `var $a = 0;\n${hello.trimEnd().replace(/\}$/, '')}    on key(F2) {\n${code}\n    }\n}\n`;
const ifs = n => inHello('if $a == 1 {\n'.repeat(n) + 'print("x");\n' + '}\n'.repeat(n));
const elses = n => inHello('if $a == 1 { print("x"); }' + ' else if $a == 2 { print("y"); }'.repeat(n));
const sums = n => inHello(`$a = ${Array(n).fill('$a').join(' + ')};`);
const PICTURE = '\npicture p {\n    file = "p.agp";\n}\n';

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
  ['picture too large', hello + PICTURE, false],
]) {
  test(name, async () => {
    const dir = join(tmp, `case${count}`);
    mkdirSync(dir);
    writeFileSync(join(dir, 'main.qv'), source);
    if (source.endsWith(PICTURE)) writeFileSync(join(dir, 'p.agp'), new Uint8Array(100000));
    assert.equal((await same(dir, 'main.qv')).files !== null, compiles);
  });
}
