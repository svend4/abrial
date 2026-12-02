import { createSlice, PayloadAction } from '@reduxjs/toolkit';

type Theme = 'light' | 'dark' | 'auto';

interface SettingsState {
  theme: Theme;
  language: string;
  notificationsEnabled: boolean;
  offlineMode: boolean;
  biometricEnabled: boolean;
  autoSync: boolean;
  syncInterval: number; // milliseconds
  cacheSize: number; // MB
  lastCacheCleared?: string;
}

const initialState: SettingsState = {
  theme: 'auto',
  language: 'en',
  notificationsEnabled: true,
  offlineMode: false,
  biometricEnabled: false,
  autoSync: true,
  syncInterval: 30000, // 30 seconds
  cacheSize: 100, // 100 MB
};

/**
 * Settings slice for Redux - handles user preferences
 */
const settingsSlice = createSlice({
  name: 'settings',
  initialState,
  reducers: {
    setTheme: (state, action: PayloadAction<Theme>) => {
      state.theme = action.payload;
    },
    setLanguage: (state, action: PayloadAction<string>) => {
      state.language = action.payload;
    },
    toggleNotifications: (state) => {
      state.notificationsEnabled = !state.notificationsEnabled;
    },
    setNotifications: (state, action: PayloadAction<boolean>) => {
      state.notificationsEnabled = action.payload;
    },
    toggleOfflineMode: (state) => {
      state.offlineMode = !state.offlineMode;
    },
    setOfflineMode: (state, action: PayloadAction<boolean>) => {
      state.offlineMode = action.payload;
    },
    toggleBiometric: (state) => {
      state.biometricEnabled = !state.biometricEnabled;
    },
    setBiometric: (state, action: PayloadAction<boolean>) => {
      state.biometricEnabled = action.payload;
    },
    setAutoSync: (state, action: PayloadAction<boolean>) => {
      state.autoSync = action.payload;
    },
    setSyncInterval: (state, action: PayloadAction<number>) => {
      state.syncInterval = action.payload;
    },
    setCacheSize: (state, action: PayloadAction<number>) => {
      state.cacheSize = action.payload;
    },
    clearCache: (state) => {
      state.lastCacheCleared = new Date().toISOString();
    },
    resetSettings: (state) => {
      return initialState;
    },
  },
});

export const {
  setTheme,
  setLanguage,
  toggleNotifications,
  setNotifications,
  toggleOfflineMode,
  setOfflineMode,
  toggleBiometric,
  setBiometric,
  setAutoSync,
  setSyncInterval,
  setCacheSize,
  clearCache,
  resetSettings,
} = settingsSlice.actions;

export default settingsSlice.reducer;
