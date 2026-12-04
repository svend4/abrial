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

  /** Stage 11: Generates or derives an RFC 8032 Ed25519 keypair locally in WASM. */
  ed25519Keygen(opts: { seed_hex?: string; actor_id?: string; passphrase?: string } = {}) {
    return this.exec<{
      ok: boolean;
      algorithm?: string;
      public_key_hex?: string;
      seed_hex?: string;
      error?: { code: string; message: string };
    }>({ op: "ed25519_keygen", ...opts });
  }

  /** Stage 11: Signs a message locally in browser/Node WASM using RFC 8032 Ed25519. */
  ed25519Sign(opts: { message: string; seed_hex?: string; actor_id?: string; passphrase?: string }) {
    return this.exec<{
      ok: boolean;
      public_key_hex?: string;
      signature_hex?: string;
      error?: { code: string; message: string };
    }>({ op: "ed25519_sign", ...opts });
  }

  /** Stage 11: Verifies an RFC 8032 Ed25519 signature locally in WASM. */
  ed25519Verify(public_key_hex: string, message: string, signature_hex: string) {
    return this.exec<{ ok: boolean; valid?: boolean; reason?: string }>({
      op: "ed25519_verify",
      public_key_hex,
      message,
      signature_hex,
    });
  }

  /** Stage 11: Offline verification of an exported Auditor bundle JSON inside WASM. */
  verifyAuditorBundle(bundle: Record<string, unknown>) {
    return this.exec<{
      ok: boolean;
      check?: {
        valid: boolean;
        bundle_sha256_valid: boolean;
        bundle_signature_present: boolean;
        bundle_signature_valid: boolean | null;
        checked_events: number;
        valid_event_signatures: number;
        errors: string[];
      };
    }>({ op: "verify_auditor_bundle", bundle });
  }
}
