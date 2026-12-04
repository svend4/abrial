/**
 * Zero-dependency browser IndexedDB persistence layer for Abrial Offline-First mode (Stage 12).
 *
 * Stores workspace `.AB` snapshots, pending Lamport-clock CRDT outbox ops, and browser-local
 * Ed25519 keypairs in IndexedDB (`abrial_offline_v1`), with an automatic in-memory fallback
 * when `indexedDB` is unavailable (e.g., jsdom/Vitest or restricted private tabs).
 */

import type { CrdtOpInput } from '../api/client';

export interface OfflineWorkspaceRecord {
  kbId: string;
  name: string;
  preset: string;
  ddl: string;
  revision: number;
  peerId: string;
  lamportClock: number;
  lastSyncedAt: number;
}

export interface QueuedCrdtRecord {
  key: string; // `${kbId}::${op.op_id}`
  kbId: string;
  op: CrdtOpInput;
  queuedAt: number;
}

export interface LocalKeypairRecord {
  actorId: string;
  publicKeyHex: string;
  seedHex: string;
  savedAt: number;
}

const DB_NAME = 'abrial_offline_v1';
const DB_VERSION = 1;
const STORE_WORKSPACES = 'workspaces';
const STORE_OUTBOX = 'crdt_outbox';
const STORE_KEYS = 'local_keys';

// In-memory fallback used automatically in jsdom / environments without IndexedDB.
const memWorkspaces = new Map<string, OfflineWorkspaceRecord>();
const memOutbox = new Map<string, QueuedCrdtRecord>();
const memKeys = new Map<string, LocalKeypairRecord>();

function hasIndexedDb(): boolean {
  return typeof globalThis !== 'undefined' && typeof globalThis.indexedDB !== 'undefined';
}

function openDb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = globalThis.indexedDB.open(DB_NAME, DB_VERSION);
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains(STORE_WORKSPACES)) {
        db.createObjectStore(STORE_WORKSPACES, { keyPath: 'kbId' });
      }
      if (!db.objectStoreNames.contains(STORE_OUTBOX)) {
        const s = db.createObjectStore(STORE_OUTBOX, { keyPath: 'key' });
        s.createIndex('by_kb', 'kbId', { unique: false });
      }
      if (!db.objectStoreNames.contains(STORE_KEYS)) {
        db.createObjectStore(STORE_KEYS, { keyPath: 'actorId' });
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error ?? new Error('Failed to open IndexedDB'));
  });
}

function idbReq<T>(req: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error ?? new Error('IndexedDB request failed'));
  });
}

export const offlineStore = {
  isPersistentIndexedDb(): boolean {
    return hasIndexedDb();
  },

  async saveWorkspaceSnapshot(record: OfflineWorkspaceRecord): Promise<void> {
    if (!hasIndexedDb()) {
      memWorkspaces.set(record.kbId, { ...record });
      return;
    }
    const db = await openDb();
    try {
      const tx = db.transaction(STORE_WORKSPACES, 'readwrite');
      await idbReq(tx.objectStore(STORE_WORKSPACES).put(record));
    } finally {
      db.close();
    }
  },

  async loadWorkspaceSnapshot(kbId: string): Promise<OfflineWorkspaceRecord | null> {
    if (!hasIndexedDb()) {
      return memWorkspaces.get(kbId) ?? null;
    }
    const db = await openDb();
    try {
      const tx = db.transaction(STORE_WORKSPACES, 'readonly');
      const res = await idbReq<OfflineWorkspaceRecord | undefined>(
        tx.objectStore(STORE_WORKSPACES).get(kbId),
      );
      return res ?? null;
    } finally {
      db.close();
    }
  },

  async listOfflineWorkspaces(): Promise<OfflineWorkspaceRecord[]> {
    if (!hasIndexedDb()) {
      return Array.from(memWorkspaces.values());
    }
    const db = await openDb();
    try {
      const tx = db.transaction(STORE_WORKSPACES, 'readonly');
      return await idbReq<OfflineWorkspaceRecord[]>(
        tx.objectStore(STORE_WORKSPACES).getAll(),
      );
    } finally {
      db.close();
    }
  },

  async enqueueCrdtOp(kbId: string, op: CrdtOpInput): Promise<void> {
    const rec: QueuedCrdtRecord = {
      key: `${kbId}::${op.op_id}`,
      kbId,
      op,
      queuedAt: Date.now(),
    };
    if (!hasIndexedDb()) {
      memOutbox.set(rec.key, rec);
      return;
    }
    const db = await openDb();
    try {
      const tx = db.transaction(STORE_OUTBOX, 'readwrite');
      await idbReq(tx.objectStore(STORE_OUTBOX).put(rec));
    } finally {
      db.close();
    }
  },

  async getOutboxOps(kbId: string): Promise<CrdtOpInput[]> {
    if (!hasIndexedDb()) {
      return Array.from(memOutbox.values())
        .filter((r) => r.kbId === kbId)
        .sort((a, b) => a.op.lamport_clock - b.op.lamport_clock)
        .map((r) => r.op);
    }
    const db = await openDb();
    try {
      const tx = db.transaction(STORE_OUTBOX, 'readonly');
      const idx = tx.objectStore(STORE_OUTBOX).index('by_kb');
      const items = await idbReq<QueuedCrdtRecord[]>(idx.getAll(kbId));
      return items
        .sort((a, b) => a.op.lamport_clock - b.op.lamport_clock)
        .map((r) => r.op);
    } finally {
      db.close();
    }
  },

  async clearOutboxOps(kbId: string, opIds: string[]): Promise<void> {
    const idSet = new Set(opIds);
    if (!hasIndexedDb()) {
      for (const opId of idSet) {
        memOutbox.delete(`${kbId}::${opId}`);
      }
      return;
    }
    const db = await openDb();
    try {
      const tx = db.transaction(STORE_OUTBOX, 'readwrite');
      const store = tx.objectStore(STORE_OUTBOX);
      await Promise.all(Array.from(idSet).map((id) => idbReq(store.delete(`${kbId}::${id}`))));
    } finally {
      db.close();
    }
  },

  async saveLocalKeypair(record: LocalKeypairRecord): Promise<void> {
    if (!hasIndexedDb()) {
      memKeys.set(record.actorId, { ...record });
      return;
    }
    const db = await openDb();
    try {
      const tx = db.transaction(STORE_KEYS, 'readwrite');
      await idbReq(tx.objectStore(STORE_KEYS).put(record));
    } finally {
      db.close();
    }
  },

  async loadLocalKeypair(actorId: string): Promise<LocalKeypairRecord | null> {
    if (!hasIndexedDb()) {
      return memKeys.get(actorId) ?? null;
    }
    const db = await openDb();
    try {
      const tx = db.transaction(STORE_KEYS, 'readonly');
      const res = await idbReq<LocalKeypairRecord | undefined>(
        tx.objectStore(STORE_KEYS).get(actorId),
      );
      return res ?? null;
    } finally {
      db.close();
    }
  },

  async listLocalKeypairs(): Promise<LocalKeypairRecord[]> {
    if (!hasIndexedDb()) {
      return Array.from(memKeys.values());
    }
    const db = await openDb();
    try {
      const tx = db.transaction(STORE_KEYS, 'readonly');
      return await idbReq<LocalKeypairRecord[]>(tx.objectStore(STORE_KEYS).getAll());
    } finally {
      db.close();
    }
  },

  /** Resets in-memory fallback stores (used by automated tests). */
  resetMemoryFallback(): void {
    memWorkspaces.clear();
    memOutbox.clear();
    memKeys.clear();
  },
};
