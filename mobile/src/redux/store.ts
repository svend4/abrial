import { configureStore } from '@reduxjs/toolkit';
import authReducer from './slices/authSlice';
import factsReducer from './slices/factsSlice';
import searchReducer from './slices/searchSlice';
import syncReducer from './slices/syncSlice';
import settingsReducer from './slices/settingsSlice';

/**
 * Redux store configuration with all slices
 */
export const store = configureStore({
  reducer: {
    auth: authReducer,
    facts: factsReducer,
    search: searchReducer,
    sync: syncReducer,
    settings: settingsReducer,
  },
  middleware: (getDefaultMiddleware) =>
    getDefaultMiddleware({
      serializableCheck: {
        ignoredActions: ['persist/PERSIST'],
        ignoredPath: ['auth.user'],
      },
    }),
});

// Export types for use in components
export type RootState = ReturnType<typeof store.getState>;
export type AppDispatch = typeof store.dispatch;
