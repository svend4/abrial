import { createSlice, PayloadAction } from '@reduxjs/toolkit';
import { Fact } from './factsSlice';

export interface SearchFilters {
  entity?: string;
  property?: string;
  minConfidence?: number;
  maxConfidence?: number;
  limit?: number;
}

interface SearchState {
  query: string;
  filters: SearchFilters;
  results: Fact[];
  loading: boolean;
  error: string | null;
  recentSearches: string[];
}

const initialState: SearchState = {
  query: '',
  filters: {
    minConfidence: 0,
    maxConfidence: 1,
    limit: 50,
  },
  results: [],
  loading: false,
  error: null,
  recentSearches: [],
};

/**
 * Search slice for Redux
 */
const searchSlice = createSlice({
  name: 'search',
  initialState,
  reducers: {
    setQuery: (state, action: PayloadAction<string>) => {
      state.query = action.payload;
    },
    setFilters: (state, action: PayloadAction<Partial<SearchFilters>>) => {
      state.filters = { ...state.filters, ...action.payload };
    },
    searchStart: (state) => {
      state.loading = true;
      state.error = null;
    },
    searchSuccess: (state, action: PayloadAction<Fact[]>) => {
      state.results = action.payload;
      state.loading = false;
      if (state.query && !state.recentSearches.includes(state.query)) {
        state.recentSearches.unshift(state.query);
        state.recentSearches = state.recentSearches.slice(0, 10);
      }
    },
    searchError: (state, action: PayloadAction<string>) => {
      state.error = action.payload;
      state.loading = false;
    },
    clearSearch: (state) => {
      state.query = '';
      state.results = [];
      state.error = null;
    },
    removeRecentSearch: (state, action: PayloadAction<string>) => {
      state.recentSearches = state.recentSearches.filter((s) => s !== action.payload);
    },
  },
});

export const { setQuery, setFilters, searchStart, searchSuccess, searchError, clearSearch, removeRecentSearch } =
  searchSlice.actions;
export default searchSlice.reducer;
