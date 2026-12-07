/**
 * Browser Local-First Runtime combining `abrial_wasm.wasm` (zero-dep Rust engine),
 * `offlineStore` (IndexedDB), and Lamport-clock CRDT auto-sync (`POST /crdt/sync`).
 */

import {
  abrialApi,
  ActorKind,
  CrdtConflict,
  CrdtOpInput,
  Dialog4CommandResult,
  Dialog4State,
} from './client';
import { AbrialWasmEngine } from './wasmBridge';
import { offlineStore, OfflineWorkspaceRecord } from '../storage/offlineStore';

export interface LocalSyncSummary {
  kbId: string;
  pushedOps: number;
  appliedRemote: number;
  serverClock: number;
  revision: number;
  conflicts: CrdtConflict[];
}

export class OfflineWasmRuntime {
  private engine: AbrialWasmEngine | null = null;
  private loadingPromise: Promise<AbrialWasmEngine> | null = null;
  private sessions = new Map<string, number>();
  private readonly wasmUrl: string;

  constructor(wasmUrl = '/wasm/abrial_wasm.wasm') {
    this.wasmUrl = wasmUrl;
  }

  /** Injects an already-instantiated WASM engine (or test stub). */
  setEngineForTesting(engine: AbrialWasmEngine | null): void {
    this.engine = engine;
    this.loadingPromise = null;
    this.sessions.clear();
  }

  isLoaded(): boolean {
    return this.engine !== null;
  }

  async ensureLoaded(): Promise<AbrialWasmEngine> {
    if (this.engine) return this.engine;
    if (!this.loadingPromise) {
      this.loadingPromise = AbrialWasmEngine.fromUrl(this.wasmUrl)
        .then((eng) => {
          this.engine = eng;
          return eng;
        })
        .catch((err) => {
          this.loadingPromise = null;
          throw err;
        });
    }
    return this.loadingPromise;
  }

  /** Snapshots the server workspace `.AB` DDL into IndexedDB and loads a live local WASM session. */
  async snapshotFromServer(
    kbId: string,
    name: string,
    preset: string,
  ): Promise<{ record: OfflineWorkspaceRecord; elapsedMs: number }> {
    const t0 = performance.now();
    const [eng, exp] = await Promise.all([
      this.ensureLoaded(),
      abrialApi.exportDdl(kbId, 'all'),
    ]);
    const existingSid = this.sessions.get(kbId);
    if (existingSid !== undefined) {
      eng.sessionDrop(existingSid);
    }
    const peerId = `browser-${kbId}`;
    const created = eng.sessionCreate(peerId, false);
    if (!created.ok || created.session_id === undefined) {
      throw new Error(created.error?.message ?? 'Failed to create local WASM session');
    }
    const sid = created.session_id;
    const loaded = eng.sessionLoadDdl(sid, exp.ddl, false, false);
    if (!loaded.ok) {
      eng.sessionDrop(sid);
      throw new Error(loaded.error?.message ?? 'Failed to load workspace DDL into local WASM');
    }
    this.sessions.set(kbId, sid);

    const record: OfflineWorkspaceRecord = {
      kbId,
      name,
      preset,
      ddl: exp.ddl,
      revision: exp.revision ?? 1,
      peerId,
      lamportClock: 0,
      lastSyncedAt: Date.now(),
    };
    await offlineStore.saveWorkspaceSnapshot(record);
    return { record, elapsedMs: Number((performance.now() - t0).toFixed(2)) };
  }

  /** Ensures a live WASM session exists for `kbId`, restoring from IndexedDB if available. */
  async ensureSession(kbId: string): Promise<{ engine: AbrialWasmEngine; sessionId: number }> {
    const eng = await this.ensureLoaded();
    const cached = this.sessions.get(kbId);
    if (cached !== undefined) {
      return { engine: eng, sessionId: cached };
    }
    const snap = await offlineStore.loadWorkspaceSnapshot(kbId);
    const peerId = snap?.peerId ?? `browser-${kbId}`;
    const created = eng.sessionCreate(peerId, false);
    if (!created.ok || created.session_id === undefined) {
      throw new Error(created.error?.message ?? 'Failed to create WASM session');
    }
    const sid = created.session_id;
    if (snap?.ddl) {
      eng.sessionLoadDdl(sid, snap.ddl, false, false);
    }
    // Replay any queued local CRDT outbox operations onto the restored session.
    const outbox = await offlineStore.getOutboxOps(kbId);
    if (outbox.length > 0) {
      eng.sessionCrdtSync(sid, outbox, 0, true);
    }
    this.sessions.set(kbId, sid);
    return { engine: eng, sessionId: sid };
  }

  /** Runs a REAL/VIRT query locally in WASM (`<1 ms` zero network roundtrip). */
  async execLocalQuery(
    kbId: string,
    expr: string,
  ): Promise<{ rows: Array<{ bindings: Record<string, string> }>; elapsedMs: number }> {
    const { engine, sessionId } = await this.ensureSession(kbId);
    const t0 = performance.now();
    const res = engine.sessionQuery(sessionId, expr, true, true);
    const elapsedMs = Number((performance.now() - t0).toFixed(2));
    if (!res.ok || !res.result) {
      throw new Error(res.error?.message ?? 'Local WASM query failed');
    }
    return { rows: res.result.rows, elapsedMs };
  }

  /** Asserts a fact locally through active Abrial rules in WASM and queues a CRDT op in IndexedDB. */
  async assertLocalFact(
    kbId: string,
    expr: string,
  ): Promise<{ op: CrdtOpInput; ddl: string; elapsedMs: number }> {
    const { engine, sessionId } = await this.ensureSession(kbId);
    const t0 = performance.now();
    const res = engine.sessionAssertFact(sessionId, expr);
    const elapsedMs = Number((performance.now() - t0).toFixed(2));
    if (!res.ok || !res.crdt_op) {
      throw new Error(res.error?.message ?? 'Local WASM fact assertion rolled back');
    }
    const op: CrdtOpInput = res.crdt_op;
    await offlineStore.enqueueCrdtOp(kbId, op);
    const existing = await offlineStore.loadWorkspaceSnapshot(kbId);
    await offlineStore.saveWorkspaceSnapshot({
      kbId,
      name: existing?.name ?? kbId,
      preset: existing?.preset ?? 'empty',
      ddl: res.ddl ?? existing?.ddl ?? '',
      revision: existing?.revision ?? 1,
      peerId: existing?.peerId ?? op.peer_id,
      lamportClock: op.lamport_clock,
      lastSyncedAt: existing?.lastSyncedAt ?? 0,
    });
    return { op, ddl: res.ddl ?? '', elapsedMs };
  }

  /** Executes an AI2DTab L1–L4 command locally in browser WASM (`<1 ms`). */
  async execLocalDialog4Command(
    kbId: string,
    command: string,
    actorId: string,
    actorKind: ActorKind,
  ): Promise<{ result: Dialog4CommandResult; dialog4: Dialog4State; elapsedMs: number }> {
    const { engine, sessionId } = await this.ensureSession(kbId);
    const t0 = performance.now();
    const res = engine.sessionDialog4Command(sessionId, command, actorId, actorKind);
    const elapsedMs = Number((performance.now() - t0).toFixed(2));
    if (!res.ok || !res.result || !res.dialog4) {
      throw new Error(res.error?.message ?? 'Local WASM dialog4 command failed');
    }
    return {
      result: res.result as unknown as Dialog4CommandResult,
      dialog4: res.dialog4 as unknown as Dialog4State,
      elapsedMs,
    };
  }

  /** Signs an arbitrary message locally inside WASM using RFC 8032 Ed25519 (private key never leaves browser!). */
  async signLocalEd25519(
    actorId: string,
    passphrase: string,
    message: string,
  ): Promise<{ publicKeyHex: string; signatureHex: string; elapsedMs: number }> {
    const eng = await this.ensureLoaded();
    const t0 = performance.now();
    const kg = eng.ed25519Keygen({ actor_id: actorId, passphrase });
    if (!kg.ok || !kg.seed_hex || !kg.public_key_hex) {
      throw new Error(kg.error?.message ?? 'Local WASM Ed25519 keygen failed');
    }
    const signed = eng.ed25519Sign({ seed_hex: kg.seed_hex, message });
    const elapsedMs = Number((performance.now() - t0).toFixed(2));
    if (!signed.ok || !signed.signature_hex || !signed.public_key_hex) {
      throw new Error(signed.error?.message ?? 'Local WASM Ed25519 sign failed');
    }
    await offlineStore.saveLocalKeypair({
      actorId,
      publicKeyHex: kg.public_key_hex,
      seedHex: kg.seed_hex,
      savedAt: Date.now(),
    });
    return {
      publicKeyHex: signed.public_key_hex,
      signatureHex: signed.signature_hex,
      elapsedMs,
    };
  }

  /** Pushes queued IndexedDB CRDT ops to `POST /api/v1/kb/{id}/crdt/sync` and merges remote deltas locally. */
  async syncWithServer(kbId: string): Promise<LocalSyncSummary> {
    const snap = await offlineStore.loadWorkspaceSnapshot(kbId);
    const outbox = await offlineStore.getOutboxOps(kbId);
    const peerId = snap?.peerId ?? `browser-${kbId}`;
    const sinceClock = snap?.lamportClock ?? 0;

    const apiRes = await abrialApi.crdtSync(kbId, outbox, sinceClock, true);

    // Clear all non-conflicting ops from local outbox.
    const conflictIds = new Set(apiRes.report.conflicts.map((c) => c.op_id));
    const syncedIds = outbox.filter((o) => !conflictIds.has(o.op_id)).map((o) => o.op_id);
    if (syncedIds.length > 0) {
      await offlineStore.clearOutboxOps(kbId, syncedIds);
    }

    // Apply server delta back into local WASM session if loaded.
    let updatedDdl = snap?.ddl ?? '';
    if (this.engine && this.sessions.has(kbId)) {
      const sid = this.sessions.get(kbId)!;
      const localSync = this.engine.sessionCrdtSync(
        sid,
        apiRes.report.delta_for_peer,
        sinceClock,
        true,
      );
      if (localSync.ok && localSync.ddl) {
        updatedDdl = localSync.ddl;
      }
    }

    await offlineStore.saveWorkspaceSnapshot({
      kbId,
      name: snap?.name ?? kbId,
      preset: snap?.preset ?? 'empty',
      ddl: updatedDdl,
      revision: apiRes.revision,
      peerId,
      lamportClock: apiRes.report.server_clock,
      lastSyncedAt: Date.now(),
    });

    return {
      kbId,
      pushedOps: syncedIds.length,
      appliedRemote: apiRes.report.delta_for_peer.length,
      serverClock: apiRes.report.server_clock,
      revision: apiRes.revision,
      conflicts: apiRes.report.conflicts,
    };
  }
}

/** Shared singleton browser offline runtime. */
export const offlineRuntime = new OfflineWasmRuntime();
