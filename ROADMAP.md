# Roadmap

This document tracks the current feature status and planned work for Kestrel.

## Legend

| Status | Meaning |
|--------|---------|
| ✅ Done | Implemented and verified |
| 🚧 In Progress | Actively being worked on |
| 📋 Planned | Designed but not yet started |
| 💡 Exploring | Under consideration |

---

## Core Infrastructure

| Feature | Status | Notes |
|---------|--------|-------|
| Monorepo workspace (pnpm + Cargo) | ✅ Done | `frontend-shared`, `frontend-mail`, `frontend-calendar`, `backend` |
| Axum REST API server | ✅ Done | Auth, messages, calendars, search, sync, health |
| SQLite database adapter | ✅ Done | Full repository implementation with FTS5 search |
| PostgreSQL database adapter | ✅ Done | Full repository implementation with tsvector search |
| Multi-tenant user isolation | ✅ Done | Composite unique keys per user+account |
| WASM plugin architecture | ✅ Done | Wasmtime runtime with WIT interface |
| Docker deployment | ✅ Done | Multi-stage build with cargo-chef caching |
| CI/CD pipeline | ✅ Done | GitHub Actions: backend, frontend, desktop, mobile, Docker |
| Release pipeline | ✅ Done | Auto-tag, GitHub Release, GHCR push |

## Mail Client

| Feature | Status | Notes |
|---------|--------|-------|
| Inbox UI with threading | ✅ Done | Keyboard-driven (J/K navigation) |
| Email body rendering | ✅ Done | Sandboxed iframe |
| Compose modal | ✅ Done | Account/from selection |
| Drafts | 📋 Planned | No server persistence or autosave today (K-1627) |
| Labels and folders | ✅ Done | Inbox, Sent, Archive, Trash (Drafts has no persistence yet - K-1627) |
| Search | ✅ Done | Full-text search via API |
| Command palette (Cmd+K) | ✅ Done | Quick actions and navigation |
| Keyboard shortcuts | ✅ Done | Vim-style navigation |
| Peek panel (split view) | ✅ Done | Notion-style sliding panel |
| Gmail sync (live) | ✅ Done | Real Gmail API via WASM plugin (mail + calendar fetch, send; flags and labels are local-only until K-1624) |
| Outlook sync (live) | ✅ Done | Real Microsoft Graph via WASM plugin (mail + calendar fetch, send; flags and labels are local-only until K-1624) |
| SMTP/API email sending | 📋 Planned | OAuth send works; SMTP submission arrives with the IMAP/SMTP plugin (K-1620) |
| Attachment handling | 🚧 In Progress | SQLite and Postgres metadata parity (PR #358) + offline client cache (K-1567); bytes still stream from provider, no CDN (K-1626) |
| Snooze | ✅ Done | Backend wakeup worker + SSE re-notify; duration defaults |
| Multi-account tabs & profiles | ✅ Done | Tabs, color markers, shortcuts, typed `AccountScope` profiles (K-1629) |
| Sync conflict detection & resolve | ✅ Done | `has_conflict`, revision restore/dismiss banner in Mail & Calendar (K-1635) |
| Rich text signatures | 📋 Planned | Basic textarea only |

## Calendar Client

| Feature | Status | Notes |
|---------|--------|-------|
| Week view | ✅ Done | Overlapping event layout algorithm |
| Day view | ✅ Done | |
| Month view | ✅ Done | |
| Event creation/editing | ✅ Done | Modal and peek panel |
| Sidebar with mini calendar | ✅ Done | Calendar account toggles |
| Keyboard shortcuts (1-7, D/W/M) | ✅ Done | View switching |
| Settings panel | ✅ Done | Start hour, weekends toggle |
| Recurring events (client) | ✅ Done | Via rrule.js for offline calculation |
| Google Calendar sync | ✅ Done | Real Google Calendar API via WASM plugin |
| Outlook Calendar sync | ✅ Done | Real Microsoft Graph Calendar API via WASM plugin |
| Drag-to-create events | ✅ Done | Week/day/N-day timeline: drag on empty slot to create |
| Drag-to-resize events | ✅ Done | Week/day/N-day timeline: drag selected event's bottom edge |
| Meeting invites and RSVP | 🚧 In Progress | Local UID upsert, RRULE preservation, and attendee PARTSTAT update (PR #353); upstream provider RSVP propagation & reminders still pending (K-1616/K-1624) |
| Read-only ICS subscription feeds | ✅ Done | `GET /feeds/calendars/:filename` with SHA-256 token & ETag/304 (`021_calendar_feeds.sql`, K-1597) |
| CalDAV export bulk-drain (slice 1) | ✅ Done | Additive WIT `calendar-export`, `CalendarExport` trait, `022_calendar_export_cursors.sql`, bounded drain loop (PR #357, K-1598) |

## Desktop & Mobile

| Feature | Status | Notes |
|---------|--------|-------|
| Windows MSI installer | ✅ Done | CI produces artifact |
| Linux .deb package | ✅ Done | CI produces artifact |
| Linux AppImage | ✅ Done | CI produces artifact |
| macOS universal .dmg | ✅ Done | CI produces artifact |
| Android APK (unsigned) | ✅ Done | CI produces artifact (aarch64 + x86_64) |
| iOS simulator build | ✅ Done | CI produces artifact |
| Android code signing | 📋 Planned | Keystore not yet configured |
| iOS code signing | 📋 Planned | Apple Developer cert not yet configured |
| Tauri auto-update | ✅ Done | Signing pubkey, endpoints, and signed updater manifest publishing in `production.yml` (K-1634) |
| Deep linking | ✅ Done | `kestrel://` / `kestrel-calendar://` registered + onOpenUrl listeners (OAuth callback + create-event actions) |

## Shared Platform

| Feature | Status | Notes |
|---------|--------|-------|
| API client library | ✅ Done | Typed HTTP wrapper for all endpoints |
| Auth store (Svelte) | ✅ Done | Reactive auth state with token management |
| Offline queue | ✅ Done | IndexedDB mutation replay on reconnect |
| Design tokens (Kestrel Slate) | ✅ Done | Dark theme with periwinkle accent |
| Settings modal | ✅ Done | Shortcut rebinding |
| Shared UI components | ✅ Done | Avatar, Button, Dropdown, Login, etc. |
| Native notifications | ✅ Done | Tauri plugin registered; Mail reply/mark_read/archive actions call API; Calendar snooze/dismiss + reminders |

## Backend Integrations

| Feature | Status | Notes |
|---------|--------|-------|
| Mock provider plugin | ✅ Done | Reference implementation for dev/test |
| Gmail WASM plugin | ✅ Done | OAuth flow, mail sync/send, calendar fetch + mutate implemented |
| Outlook WASM plugin | ✅ Done | OAuth flow, mail sync/send, calendar fetch + mutate implemented |
| SSE real-time sync stream | ✅ Done | `/api/sync/stream` endpoint |
| Background sync daemon | ✅ Done | Configurable interval |
| Incremental sync cursors | 📋 Planned | Sync always sends cursor None; no delta or deletion reconciliation (K-1625) |
| Two-way action sync | 📋 Planned | Flags, labels, move and delete are local-only today (K-1624) |
| Push notifications (FCM/APNs) | 📋 Planned | |
| Contact address book | 📋 Planned | CardDAV sync plus autocomplete (K-1623) |
| CalDAV server exposure | 💡 Exploring | Long-term roadmap (DEC-022) |
| Custom IMAP providers | 📋 Planned | IMAP/SMTP as a WASM plugin (K-1620) |

---

## Version History

| Version | Date | Highlights |
|---------|------|------------|
| v0.1.0 | _Unreleased_ | Initial release — full UI for Mail and Calendar, backend API, dual DB support, CI/CD pipeline, Docker deployment |
| v0.3.x (`dev`) | _Unreleased on `main`_ | Security hardening, forms ingest, ICS feeds & UID upsert, CalDAV export slice 1, sync conflict banners, Tauri version-parity gate, Postgres attachment parity |
