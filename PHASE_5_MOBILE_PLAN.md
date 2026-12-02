# Phase 5.1: Mobile App Development Plan
**Date:** 2026-12-02  
**Component:** React Native Cross-Platform Mobile  
**Status:** 🚀 **STARTING IMPLEMENTATION**

---

## 📱 Mobile App Overview

**Goal:** Cross-platform iOS and Android app with offline-first architecture, real-time sync, and native performance.

**Tech Stack:**
- React Native + Expo (fastest development path)
- TypeScript (type safety)
- Redux (state management)
- SQLite (offline database)
- AsyncStorage (key-value store)
- Axios (HTTP client)
- Socket.io-client (real-time updates)

**Features:**
- Browse knowledge base
- Full-text search with filters
- View fact details and relationships
- Add comments and edit suggestions
- Create new facts
- Offline mode with sync queue
- Dark/light theme
- Biometric login (fingerprint/Face ID)
- Push notifications

---

## 🏗 Architecture

```
┌─────────────────────────────────────────┐
│         React Native UI Layer           │
│  (Screens, Components, Navigation)      │
└──────────────┬──────────────────────────┘
               │
        ┌──────▼──────┐
        │    Redux    │
        │   Store     │
        └──────┬──────┘
               │
     ┌─────────┴──────────┐
     │                    │
  ┌──▼──────┐      ┌──────▼───┐
  │ SQLite  │      │ Axios    │
  │  Local  │      │  HTTP    │
  │  DB     │      │ Client   │
  └─────────┘      └──────────┘
     │                    │
     └────────┬───────────┘
              │
       ┌──────▼──────┐
       │  Sync Queue │
       │  & Conflict │
       │ Resolution  │
       └─────────────┘
```

---

## 📋 Project Structure

```
mobile/
├── app.json                    # Expo configuration
├── package.json               # Dependencies
├── tsconfig.json              # TypeScript config
├── babel.config.js            # Babel configuration
├── src/
│   ├── App.tsx               # Root component
│   ├── screens/              # Screen components
│   │   ├── SplashScreen.tsx
│   │   ├── LoginScreen.tsx
│   │   ├── HomeScreen.tsx
│   │   ├── SearchScreen.tsx
│   │   ├── FactDetailScreen.tsx
│   │   ├── CreateFactScreen.tsx
│   │   ├── CommentsScreen.tsx
│   │   ├── SettingsScreen.tsx
│   │   └── SyncStatusScreen.tsx
│   ├── components/           # Reusable components
│   │   ├── FactCard.tsx
│   │   ├── RelationshipCard.tsx
│   │   ├── CommentItem.tsx
│   │   ├── SearchBar.tsx
│   │   ├── FilterPanel.tsx
│   │   ├── SyncIndicator.tsx
│   │   ├── PresenceIndicator.tsx
│   │   └── ErrorBoundary.tsx
│   ├── navigation/           # Navigation setup
│   │   ├── RootNavigator.tsx
│   │   ├── AuthNavigator.tsx
│   │   └── MainNavigator.tsx
│   ├── redux/                # State management
│   │   ├── store.ts
│   │   ├── slices/
│   │   │   ├── authSlice.ts
│   │   │   ├── factsSlice.ts
│   │   │   ├── searchSlice.ts
│   │   │   ├── syncSlice.ts
│   │   │   └── settingsSlice.ts
│   │   └── middleware/
│   │       └── syncMiddleware.ts
│   ├── db/                   # Database layer
│   │   ├── sqliteManager.ts
│   │   ├── migrations.ts
│   │   └── queries.ts
│   ├── services/             # API & sync services
│   │   ├── apiClient.ts
│   │   ├── authService.ts
│   │   ├── factService.ts
│   │   ├── syncService.ts
│   │   ├── notificationService.ts
│   │   └── biometricService.ts
│   ├── hooks/                # Custom React hooks
│   │   ├── useAuth.ts
│   │   ├── useOfflineSync.ts
│   │   ├── useFacts.ts
│   │   ├── useSearch.ts
│   │   └── useWebSocket.ts
│   ├── utils/                # Utilities
│   │   ├── validators.ts
│   │   ├── formatters.ts
│   │   ├── errors.ts
│   │   ├── constants.ts
│   │   └── helpers.ts
│   ├── types/                # TypeScript types
│   │   ├── index.ts
│   │   ├── api.ts
│   │   ├── models.ts
│   │   └── redux.ts
│   ├── styles/               # Theme & styles
│   │   ├── theme.ts
│   │   ├── colors.ts
│   │   └── typography.ts
│   └── assets/               # Images, icons, fonts
│       ├── images/
│       ├── icons/
│       └── fonts/
└── __tests__/                # Jest tests
    ├── components/
    ├── services/
    └── utils/
```

---

## 🎯 Development Phases

### Phase 1: Project Setup (Week 1)
- [ ] Initialize Expo project
- [ ] Set up TypeScript
- [ ] Configure Redux store
- [ ] Set up navigation structure
- [ ] Create theme/styling system
- [ ] Install dependencies

### Phase 2: Authentication (Week 1)
- [ ] Login screen UI
- [ ] JWT token management
- [ ] AsyncStorage persistence
- [ ] Biometric authentication
- [ ] Session management
- [ ] Logout functionality

### Phase 3: Core Features (Week 2)
- [ ] Home/Dashboard screen
- [ ] Search with filters
- [ ] Fact detail view
- [ ] Relationship display
- [ ] Comments section
- [ ] Create new fact flow

### Phase 4: Offline & Sync (Week 2)
- [ ] SQLite database setup
- [ ] Offline data persistence
- [ ] Sync queue management
- [ ] Conflict resolution
- [ ] Sync status indicator
- [ ] Background sync

### Phase 5: Real-Time Updates (Week 3)
- [ ] WebSocket connection
- [ ] Live presence indicators
- [ ] Real-time comments
- [ ] Typing indicators
- [ ] Activity feed
- [ ] Push notifications

### Phase 6: Polish & Testing (Week 3)
- [ ] Error handling
- [ ] Loading states
- [ ] Empty states
- [ ] Unit tests
- [ ] Integration tests
- [ ] Performance optimization

### Phase 7: Build & Release (Week 4)
- [ ] iOS build & signing
- [ ] Android build & signing
- [ ] App Store submission
- [ ] Google Play submission
- [ ] Release notes
- [ ] Marketing materials

---

## 📱 Key Screens

### 1. Splash Screen
- App logo animation
- Authentication check
- Load user session
- Redirect to login or home

### 2. Login Screen
- Email/password fields
- Login button
- Biometric option
- Sign up link
- Forgot password link
- Error messaging

### 3. Home Screen
- Welcome message
- Recent facts list
- Quick stats (total facts, relationships)
- Sync status indicator
- Navigation tabs
- Pull-to-refresh

### 4. Search Screen
- Search input with suggestions
- Filter panel (entity, property, confidence)
- Results list with pagination
- Fact cards with preview
- Filter chips (selected filters)
- Clear filters button

### 5. Fact Detail Screen
- Fact heading and properties
- Confidence score visualization
- Relationship section (expandable)
- Comments section
- Edit/delete actions
- Share button
- Add to favorites

### 6. Create Fact Screen
- Entity input
- Property input
- Value input
- Confidence slider
- Tags input
- Submit button
- Cancel button
- Form validation

### 7. Comments Screen
- Comment list (threaded)
- Comment input box
- User avatars
- Timestamps
- Reactions (👍)
- Delete comment option

### 8. Settings Screen
- Theme selector (light/dark)
- Language selection
- Notification settings
- Sync settings
- Offline mode toggle
- Clear cache option
- About section
- Logout button

### 9. Sync Status Screen
- Pending changes list
- Sync progress
- Conflict list
- Resolve conflicts UI
- Retry failed syncs
- Sync history

---

## 🗄 SQLite Database Schema

```sql
-- Users table
CREATE TABLE users (
  id TEXT PRIMARY KEY,
  email TEXT UNIQUE NOT NULL,
  name TEXT,
  avatar_url TEXT,
  roles TEXT,  -- JSON array
  created_at DATETIME,
  updated_at DATETIME
);

-- Facts table
CREATE TABLE facts (
  id TEXT PRIMARY KEY,
  kb_id TEXT NOT NULL,
  entity_id TEXT NOT NULL,
  property TEXT NOT NULL,
  value TEXT,
  confidence REAL,
  created_by TEXT,
  created_at DATETIME,
  updated_at DATETIME,
  _synced BOOLEAN DEFAULT 0,
  _dirty BOOLEAN DEFAULT 0
);

-- Relationships table
CREATE TABLE relationships (
  id TEXT PRIMARY KEY,
  source_fact_id TEXT NOT NULL,
  target_fact_id TEXT NOT NULL,
  type TEXT NOT NULL,
  strength REAL,
  created_at DATETIME,
  _synced BOOLEAN DEFAULT 0
);

-- Comments table
CREATE TABLE comments (
  id TEXT PRIMARY KEY,
  fact_id TEXT NOT NULL,
  user_id TEXT NOT NULL,
  text TEXT NOT NULL,
  created_at DATETIME,
  updated_at DATETIME,
  _synced BOOLEAN DEFAULT 0,
  _dirty BOOLEAN DEFAULT 0
);

-- Sync queue (pending changes)
CREATE TABLE sync_queue (
  id TEXT PRIMARY KEY,
  entity_type TEXT,  -- fact|relationship|comment
  entity_id TEXT,
  operation TEXT,   -- create|update|delete
  payload TEXT,     -- JSON
  created_at DATETIME,
  retry_count INTEGER DEFAULT 0,
  last_error TEXT
);

-- Search cache
CREATE TABLE search_cache (
  id TEXT PRIMARY KEY,
  query TEXT,
  filters TEXT,     -- JSON
  results TEXT,     -- JSON
  created_at DATETIME,
  expires_at DATETIME
);

-- Local settings
CREATE TABLE settings (
  key TEXT PRIMARY KEY,
  value TEXT,
  updated_at DATETIME
);
```

---

## 🔐 Security & Authentication

### JWT Token Management
- Store token in Secure Storage (not plain AsyncStorage)
- Auto-refresh before expiration
- Clear on logout
- Validate token signature

### Biometric Authentication
- Fingerprint on Android
- Face ID on iOS
- Fallback to PIN
- Require biometric for sensitive ops

### Data Encryption
- Encrypt sensitive data at rest
- Use TweetNaCl.js for encryption
- Secure HTTP (HTTPS only)
- Certificate pinning

---

## 📊 Redux State Structure

```typescript
{
  auth: {
    user: User | null
    token: string | null
    isLoading: boolean
    error: string | null
  }
  facts: {
    items: Fact[]
    loading: boolean
    error: string | null
    currentPage: number
    hasMore: boolean
  }
  search: {
    query: string
    filters: SearchFilters
    results: Fact[]
    loading: boolean
    error: string | null
  }
  sync: {
    pending: SyncItem[]
    syncing: boolean
    lastSync: Date | null
    conflicts: Conflict[]
    error: string | null
  }
  settings: {
    theme: 'light' | 'dark'
    language: string
    notificationsEnabled: boolean
    offlineMode: boolean
  }
}
```

---

## 🔄 Offline Sync Strategy

### Conflict Resolution
1. **Last-Write-Wins:** Newer change wins
2. **User Choice:** Prompt to resolve manually
3. **Merge:** Combine non-conflicting fields
4. **Server Authority:** Server copy wins

### Sync Queue
- Track pending changes in SQLite
- Batch sync for efficiency
- Retry with exponential backoff
- Handle network errors gracefully

### Real-Time Sync
- Listen to server updates via WebSocket
- Apply changes optimistically
- Update SQLite cache
- Show sync status to user

---

## 📲 Deployment

### iOS
- Requires Apple Developer account
- Code signing certificate
- Provisioning profiles
- TestFlight beta testing
- App Store submission

### Android
- Requires Google Play Developer account
- Signing key generation
- Build signing
- Google Play Console
- Release tracks

### Development Build
```bash
expo build:ios
expo build:android
```

### Preview on Device
```bash
expo start
# Scan QR code with Expo app
```

---

## 🧪 Testing Strategy

### Unit Tests
- Redux actions and reducers
- Utility functions
- Validators
- Formatters

### Integration Tests
- API client calls
- Database operations
- Sync workflows
- Authentication flow

### E2E Tests
- Login flow
- Create fact workflow
- Search and filter
- Offline sync
- Real-time updates

---

## ✅ Success Criteria

✅ App runs on iOS and Android  
✅ Offline mode fully functional  
✅ Sync with server working  
✅ Real-time updates streaming  
✅ Authentication secure  
✅ Performance smooth (60 FPS)  
✅ Battery impact minimal  
✅ App Store ready  

---

## 📦 Dependencies

```json
{
  "react-native": "latest",
  "expo": "latest",
  "typescript": "^4.9",
  "@react-native-async-storage/async-storage": "^1.17",
  "react-native-sqlite-storage": "^6.0",
  "redux": "^4.2",
  "@reduxjs/toolkit": "^1.9",
  "axios": "^1.3",
  "socket.io-client": "^4.5",
  "react-native-elements": "^3.4",
  "@react-native-menu/menu-actions": "^1.2",
  "react-native-vector-icons": "^9.1",
  "@react-navigation/native": "^6.1",
  "@react-navigation/bottom-tabs": "^6.5",
  "tweetnacl": "^1.0",
  "uuid": "^9.0"
}
```

---

## 🚀 Next Steps

1. **Initialize Expo project**
2. **Set up navigation structure**
3. **Create authentication flow**
4. **Build core screens**
5. **Implement SQLite**
6. **Connect to API**
7. **Add offline sync**
8. **Integrate WebSocket**
9. **Polish UI/UX**
10. **Test and deploy**

---

**Phase 5.1 Mobile Status:** 🚀 **READY TO IMPLEMENT**

