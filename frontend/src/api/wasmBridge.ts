/**
 * Zero-dependency browser & Node.js bridge for `abrial_wasm.wasm` (Stage 9C / C4).
 * Uses standard `WebAssembly.instantiate` + linear memory UTF-8 JSON exchange.
 */

export interface AbrialWasmExports {
  memory: WebAssembly.Memory;
  abrial_alloc(len: number): number;
  abrial_dealloc(ptr: number, len: number): void;
  abrial_version(): bigint;
  abrial_exec_json(ptr: number, len: number): bigint;
}

export class AbrialWasmEngine {
  private readonly exports: AbrialWasmExports;
  private readonly encoder = new TextEncoder();
  private readonly decoder = new TextDecoder("utf-8");

  private constructor(exports: AbrialWasmExports) {
    this.exports = exports;
  }

  /** Instantiates the compiled `abrial_wasm.wasm` binary from raw bytes or ArrayBuffer. */
  static async fromBytes(bytes: BufferSource): Promise<AbrialWasmEngine> {
    const { instance } = await WebAssembly.instantiate(bytes, {});
    return new AbrialWasmEngine(instance.exports as unknown as AbrialWasmExports);
  }

  /** Fetches and instantiates `abrial_wasm.wasm` from a URL (browser local-first mode). */
  static async fromUrl(url: string): Promise<AbrialWasmEngine> {
    const resp = await fetch(url);
    if (!resp.ok) {
      throw new Error(`Failed to fetch WASM module from ${url}: HTTP ${resp.status}`);
    }
    const buf = await resp.arrayBuffer();
    return AbrialWasmEngine.fromBytes(buf);
  }

  private readAndFree(packed: bigint): string {
    const ptr = Number(packed >> 32n);
    const len = Number(packed & 0xffffffffn);
    if (ptr === 0 || len === 0) return "";
    const view = new Uint8Array(this.exports.memory.buffer, ptr, len);
    const text = this.decoder.decode(view);
    this.exports.abrial_dealloc(ptr, len);
    return text;
  }

  version(): Record<string, unknown> {
    return JSON.parse(this.readAndFree(this.exports.abrial_version()));
  }

  exec<T = Record<string, unknown>>(payload: Record<string, unknown>): T {
    const encoded = this.encoder.encode(JSON.stringify(payload));
    const ptr = this.exports.abrial_alloc(encoded.length);
    try {
      new Uint8Array(this.exports.memory.buffer, ptr, encoded.length).set(encoded);
      const packed = this.exports.abrial_exec_json(ptr, encoded.length);
      return JSON.parse(this.readAndFree(packed)) as T;
    } finally {
      this.exports.abrial_dealloc(ptr, encoded.length);
    }
  }
}
