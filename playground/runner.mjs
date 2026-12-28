const wasiModule = 'wasi_snapshot_preview1';
const pageSize = 65_536;
const maxModuleBytes = 16_384;
const maxOutputBytes = 256;
const maxVectors = 8;
const outputDecoder = new TextDecoder('utf-8', { fatal: true });

export const cases = Object.freeze({
  inRange: Object.freeze({ left: 18, right: 24 }),
  atLimit: Object.freeze({ left: 250, right: 5 }),
  overflow: Object.freeze({ left: 255, right: 1 }),
});

export async function runExercise(caseId, { signal } = {}) {
  if (!Object.hasOwn(cases, caseId)) {
    throw new Error('Select one of the supplied exercise cases.');
  }

  const response = await fetch(new URL('./checked-add.wasm', import.meta.url), {
    credentials: 'omit',
    mode: 'same-origin',
    redirect: 'error',
    signal,
  });
  if (!response.ok || !response.body) {
    throw new Error('The WebAssembly exercise could not be loaded.');
  }
  const module = await WebAssembly.compile(await readExercise(response.body));
  checkInterface(module);

  const stdout = createStdout();
  const instance = await WebAssembly.instantiate(module, {
    [wasiModule]: { fd_write: stdout.write },
  });
  const { memory, _initialize, run_case } = instance.exports;
  if (memory.buffer.byteLength !== pageSize) {
    throw new Error('Unexpected exercise memory size.');
  }
  stdout.attach(memory);
  _initialize();
  const { left, right } = cases[caseId];
  const status = run_case(left, right);
  if (status !== 0 || memory.buffer.byteLength !== pageSize) {
    throw new Error('The WebAssembly exercise did not complete.');
  }
  return stdout.output();
}

async function readExercise(body) {
  const reader = body.getReader();
  const bytes = new Uint8Array(maxModuleBytes);
  let size = 0;
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) return bytes.subarray(0, size);
      if (value.length > bytes.length - size) {
        await reader.cancel();
        throw new Error('The WebAssembly exercise exceeds its size limit.');
      }
      bytes.set(value, size);
      size += value.length;
    }
  } finally {
    reader.releaseLock();
  }
}

function checkInterface(module) {
  const imports = WebAssembly.Module.imports(module);
  const exports = WebAssembly.Module.exports(module);
  const [fdWrite] = imports;
  const expectedExports = new Map([
    ['memory', 'memory'],
    ['_initialize', 'function'],
    ['run_case', 'function'],
  ]);
  if (
    imports.length !== 1 ||
    fdWrite.module !== wasiModule ||
    fdWrite.name !== 'fd_write' ||
    fdWrite.kind !== 'function' ||
    exports.length !== expectedExports.size ||
    exports.some(({ name, kind }) => expectedExports.get(name) !== kind)
  ) {
    throw new Error('Unexpected WebAssembly exercise interface.');
  }
}

const errno = Object.freeze({ badDescriptor: 8, fault: 21, invalid: 28, noSpace: 51 });

export function createStdout() {
  const bytes = new Uint8Array(maxOutputBytes);
  let size = 0;
  let memory;

  return {
    attach(guestMemory) {
      memory = guestMemory;
    },
    write(fd, vectorPointer, vectorCount, writtenPointer) {
      if (fd !== 1) return errno.badDescriptor;
      if (!memory || memory.buffer.byteLength !== pageSize) return errno.fault;
      vectorPointer >>>= 0;
      vectorCount >>>= 0;
      writtenPointer >>>= 0;
      if (vectorCount > maxVectors) return errno.invalid;
      if (!fits(vectorPointer, vectorCount * 8) || !fits(writtenPointer, 4)) {
        return errno.fault;
      }

      const view = new DataView(memory.buffer);
      const vectors = [];
      let length = 0;
      for (let index = 0; index < vectorCount; index++) {
        const pointer = view.getUint32(vectorPointer + index * 8, true);
        const count = view.getUint32(vectorPointer + index * 8 + 4, true);
        if (!fits(pointer, count)) return errno.fault;
        if (count > maxOutputBytes - size - length) return errno.noSpace;
        vectors.push(new Uint8Array(memory.buffer, pointer, count));
        length += count;
      }

      // Validate every vector before copying, and capture bytes before updating guest memory.
      for (const segment of vectors) {
        bytes.set(segment, size);
        size += segment.length;
      }
      view.setUint32(writtenPointer, length, true);
      return 0;
    },
    output() {
      return outputDecoder.decode(bytes.subarray(0, size));
    },
  };
}

function fits(pointer, length) {
  return pointer <= pageSize && length <= pageSize - pointer;
}
