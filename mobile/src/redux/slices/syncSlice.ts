import { createSlice, PayloadAction } from '@reduxjs/toolkit';

export interface SyncItem {
  id: string;
  entityType: 'fact' | 'relationship' | 'comment';
  entityId: string;
  operation: 'create' | 'update' | 'delete';
  payload: Record<string, any>;
  createdAt: string;
  retryCount: number;
  lastError?: string;
}

export interface Conflict {
  id: string;
  localData: Record<string, any>;
  serverData: Record<string, any>;
  resolvedData?: Record<string, any>;
  resolved: boolean;
}

interface SyncState {
  pending: SyncItem[];
  syncing: boolean;
  lastSync: string | null;
  conflicts: Conflict[];
  error: string | null;
  isOnline: boolean;
  syncProgress: number;
}

const initialState: SyncState = {
  pending: [],
  syncing: false,
  lastSync: null,
  conflicts: [],
  error: null,
  isOnline: true,
  syncProgress: 0,
};

/**
 * Sync slice for Redux - handles offline changes and conflict resolution
 */
const syncSlice = createSlice({
  name: 'sync',
  initialState,
  reducers: {
    addPending: (state, action: PayloadAction<SyncItem>) => {
      state.pending.unshift(action.payload);
    },
    removePending: (state, action: PayloadAction<string>) => {
      state.pending = state.pending.filter((item) => item.id !== action.payload);
    },
    syncStart: (state) => {
      state.syncing = true;
      state.error = null;
      state.syncProgress = 0;
    },
    syncProgress: (state, action: PayloadAction<number>) => {
      state.syncProgress = action.payload;
    },
    syncSuccess: (state) => {
      state.syncing = false;
      state.pending = [];
      state.lastSync = new Date().toISOString();
      state.syncProgress = 100;
    },
    syncError: (state, action: PayloadAction<string>) => {
      state.error = action.payload;
      state.syncing = false;
    },
    setOnlineStatus: (state, action: PayloadAction<boolean>) => {
      state.isOnline = action.payload;
    },
    addConflict: (state, action: PayloadAction<Conflict>) => {
      state.conflicts.push(action.payload);
    },
    resolveConflict: (state, action: PayloadAction<{ id: string; resolvedData: Record<string, any> }>) => {
      const conflict = state.conflicts.find((c) => c.id === action.payload.id);
      if (conflict) {
        conflict.resolved = true;
        conflict.resolvedData = action.payload.resolvedData;
      }
    },
    clearConflicts: (state) => {
      state.conflicts = [];
    },
    retryPending: (state, action: PayloadAction<string>) => {
      const item = state.pending.find((p) => p.id === action.payload);
      if (item) {
        item.retryCount += 1;
        item.lastError = undefined;
      }
    },
  },
});

export const {
  addPending,
  removePending,
  syncStart,
  syncProgress,
  syncSuccess,
  syncError,
  setOnlineStatus,
  addConflict,
  resolveConflict,
  clearConflicts,
  retryPending,
} = syncSlice.actions;

export default syncSlice.reducer;
