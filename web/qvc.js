// Compiles Questive projects with qvc.wasm, in a web page or in Node.js.
//
//   const module = await WebAssembly.compileStreaming(fetch('qvc.wasm'));
//   const { files, diagnostics } = await compile(module, 'game/main.qv', {
//     'game/main.qv': 'object ego { ...',
//     'game/art/beach.agp': new Uint8Array(...),
//   });
//
// The project's files are by path from its root, with / as the separator, and
// each is a string or a Uint8Array.  files has the game's files by name, as
// Uint8Arrays, or is null if there are errors.  diagnostics is the errors and
// warnings as qvc prints them, or is empty.
export async function compile(module, main, project) {
  // Afresh each time, which frees the last one's memory.
  const { memory, qvc_alloc, qvc_compile } = (await WebAssembly.instantiate(module)).exports;

  // See src/lib.rs for the messages.
  const encoder = new TextEncoder();
  const bytes = value => typeof value === 'string' ? encoder.encode(value) : value;
  const items = [main, ...Object.entries(project).flat()].map(bytes);
  const length = items.reduce((sum, item) => sum + 4 + item.length, 0);
  const message = qvc_alloc(length);
  let view = new DataView(memory.buffer);
  let at = message;
  for (const item of items) {
    view.setUint32(at, item.length, true);
    new Uint8Array(memory.buffer, at + 4).set(item);
    at += 4 + item.length;
  }

  at = qvc_compile(message, length);
  // It may have grown, which replaces the buffer.
  view = new DataView(memory.buffer);
  const end = at + 4 + view.getUint32(at, true);
  at += 4;
  const answer = [];
  while (at < end) {
    const size = view.getUint32(at, true);
    answer.push(new Uint8Array(memory.buffer.slice(at + 4, at + 4 + size)));
    at += 4 + size;
  }

  const [status, diagnostics, ...rest] = answer;
  const text = value => new TextDecoder().decode(value);
  const files = {};
  for (let i = 0; i < rest.length; i += 2) files[text(rest[i])] = rest[i + 1];
  return { files: text(status) === 'ok' ? files : null, diagnostics: text(diagnostics) };
}
