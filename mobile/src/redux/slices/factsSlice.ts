import { createSlice, PayloadAction } from '@reduxjs/toolkit';

export interface Fact {
  id: string;
  kb_id: string;
  entity_id: string;
  property: string;
  value: string | boolean | number;
  confidence: number;
  created_by?: string;
  created_at?: string;
  updated_at?: string;
  _synced?: boolean;
  _dirty?: boolean;
}

interface FactsState {
  items: Fact[];
  loading: boolean;
  error: string | null;
  currentPage: number;
  hasMore: boolean;
  total: number;
}

const initialState: FactsState = {
  items: [],
  loading: false,
  error: null,
  currentPage: 0,
  hasMore: true,
  total: 0,
};

/**
 * Facts slice for Redux
 */
const factsSlice = createSlice({
  name: 'facts',
  initialState,
  reducers: {
    fetchStart: (state) => {
      state.loading = true;
      state.error = null;
    },
    fetchSuccess: (state, action: PayloadAction<{ items: Fact[]; hasMore: boolean; total: number }>) => {
      state.items = [...state.items, ...action.payload.items];
      state.hasMore = action.payload.hasMore;
      state.total = action.payload.total;
      state.loading = false;
    },
    fetchError: (state, action: PayloadAction<string>) => {
      state.error = action.payload;
      state.loading = false;
    },
    addFact: (state, action: PayloadAction<Fact>) => {
      state.items.unshift(action.payload);
      state.total += 1;
    },
    updateFact: (state, action: PayloadAction<Fact>) => {
      const index = state.items.findIndex((f) => f.id === action.payload.id);
      if (index !== -1) {
        state.items[index] = action.payload;
      }
    },
    deleteFact: (state, action: PayloadAction<string>) => {
      state.items = state.items.filter((f) => f.id !== action.payload);
      state.total -= 1;
    },
    clearFacts: (state) => {
      state.items = [];
      state.currentPage = 0;
      state.total = 0;
      state.hasMore = true;
    },
  },
});

export const { fetchStart, fetchSuccess, fetchError, addFact, updateFact, deleteFact, clearFacts } = factsSlice.actions;
export default factsSlice.reducer;
