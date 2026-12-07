# Handover

Notes for whoever works on this next. README covers using, installing and releasing.

## Layout

```
app/                  the app: pure Rust, egui/eframe (glow, wgpu fallback). No WebView, no Node.
  build.rs            bakes PMCET_REPO; exe icon, version info, manifest
  .cargo/config.toml  static CRT, so the exe needs no VC++ runtime
  assets/             icon, manifest, fonts (Inter, Anek Bangla)
  src/main.rs         startup order, single instance, window, close handler, fatal error boxes
  src/paths.rs        where the exe and tracker.db live
  src/db.rs           SQLite: schema, migrations, every read/write, import/export, backups
  src/db_real_tests.rs  tests against copies of real tracker.db files (tests/fixtures/)
  src/worker.rs       background thread: every DB write, export/import/backup/restore; returns a fresh snapshot
  src/updater.rs      GitHub release check, download, verify, exe swap, restart (blocking reqwest, own threads)
  src/wincred.rs      Windows Credential Manager (the portal's saved sign-in)
  src/portal/         optional Firestore portal: auth (Google loopback + PKCE → Firebase), fs (REST + value
                      codec), cache (portal_cache.db), model (portal helper rules), worker (sync, writes, queue)
  src/instance.rs     single-instance mutex + focusing the running window
  src/settings.rs     theme, check-at-startup, business name, portal config, window state
                      (%APPDATA%\com.pmcomputers.eventtracker)
  src/format.rs       dates, Bangla day names, sizes
  src/ui/             mod.rs (app state, pages, actions, keyboard), topbar, table (virtualized), shoplist,
                      dialogs (new entry, entry, shops, history, confirm), data (backup & export),
                      updates, settings_dlg, sales (Add sale), warranty (Warranty log), portal_ui
                      (portal replies, undo, refresh button, sheets), overlay (modals, popovers,
                      toasts, tooltips), widgets, theme, icons, paint
Branding/             logos
PARITY.md             every behaviour of v2.0.0 and how the new build matches it
```

The UI thread never touches the database or the disk. It keeps the last `Snapshot { events, shops }`
in memory; every write goes to the worker thread, which sends back a fresh snapshot that replaces it.
Filtered/sorted views are rebuilt only when the snapshot, filter or sort changes. The table only
lays out the visible rows.

## Data compatibility (do not break)

`tracker.db` is shared with the old Python app (v1.x). Keep:

- Tables `shops`, `events`, `activity_history`, column names and types.
- Timestamps as naive local time `YYYY-MM-DDTHH:MM:SS.ffffff` (Python `datetime.now().isoformat()`).
- `events.notes`: plain text (old) or a JSON array `[{"text","time"}]`. `parse_entries` reads every shape the old app wrote; `entries_to_notes` writes JSON.
- `status`: `pending` | `resolved` (old `in_progress` is normalized to `pending` on open).
- History older than 60 days is pruned when History opens.

Schema changes: bump `SCHEMA_VERSION` in db.rs and add an additive step in `migrate()` (new tables/columns with defaults only). A newer schema than the app knows is logged and left alone.

`cargo test opens_legacy_python_database` with `PMCET_LEGACY_DB=<copy of an old db>` checks real old data.

## Updater

- Release assets (names are a contract with installed apps, including old Python ones): `PMCET-Single-win64.exe`, `PMCET-Portable-win64.zip` (exe only), `SHA256SUMS.txt`.
- The repo is public: the check is anonymous. An env `PMCET_GITHUB_TOKEN`/`GITHUB_TOKEN`/`GH_TOKEN` is used first if set (rate limit only).
- Download goes through the API asset URL; redirects are followed by hand and the Authorization header is dropped off api.github.com.
- Verified by GitHub's asset `digest` or `SHA256SUMS.txt`, plus an `MZ` header check.
- Install: download to `<stem>.new.exe` → `prepare_for_update` (WAL checkpoint, backup to `backups/`, keep 10) → `frozen = true` (the worker refuses every write) → rename running exe to `<stem>.old.exe`, new into place → write `.pmcet_updated.json` → start new exe with `--after=<pid>` → exit.
- New exe waits for the old PID (≤20 s) before the single-instance check, deletes leftovers, reads the marker and shows "Updated to version X".
- Version comparison is semver-ish (`newer()`); the tag must equal the `app/Cargo.toml` version (CI checks).

## Building

- Windows only. Rust stable + MSVC + Windows SDK. No Node.
- `cd app; cargo build --release` → `app/target/release/EventTracker.exe` (single file, imports only Windows system DLLs).
- CI (`.github/workflows/release.yml`): every push runs clippy (`-D warnings`) and the tests; a `v*` tag also builds and publishes the release.

## Firestore portal (hidden module)

Settings → click the version 5 times → project ID, web API key, OAuth "Desktop app" client ID/secret,
the "Firestore portal pages" switch and Google sign-in. Pages: **Add sale**, **Warranty log** (the
`product_tracker` collection). Nothing project-specific is compiled in.

- **Sign-in**: browser → `127.0.0.1:<port>` redirect with PKCE → Google ID token → Firebase
  `accounts:signInWithIdp` → Firebase refresh token in Credential Manager `PMCET:portal:<project>`.
  Every Firestore call carries the Firebase ID token, so the project's security rules apply as on the web.
- **Cache**: `portal_cache.db` beside `tracker.db` (docs, bookmarks, offline queue, applied audit ids).
- **Sync** (no polling: start, opening a page, before saves, focus after 5 min, the refresh button):
  first time / Shift+click / weekly → full read of `sales`, `product_tracker`, `shops`, anchored at the
  newest `audit_log.timestamp`. Otherwise `audit_log where timestamp > anchor − 10 min`, de-duplicated
  by audit id; per document a final delete drops it (no read), anything else is re-fetched by id.
  Off days (`settings/store_off_days`) are re-read at most every 6 hours.
- **Writes** are one `:commit` each: the document plus the `audit_log` row the web portal writes
  (`entityType`, `entityId`, `action`, `before`, `after`, `author`, `timestamp` = server time,
  `timestampMillis`). Edits carry an `updateTime` precondition; a refusal opens the "Changed on the web"
  sheet. New product numbers come from the cache and are confirmed with a `trackNum ==` query.
- **Offline**: a write that can't reach Firestore is applied to the cache, queued, and sent at the next
  sync; one that no longer applies is dropped with a toast.
- Field shapes match the web portal exactly (see `portal/worker.rs`), whole numbers go out as
  `integerValue` like the JS SDK.

## UI rules followed

Plain surfaces, sentence-case muted labels, no explainer subtitles, no repeated information on one screen, compact one-row controls. Bangla day names use Anek Bangla (same as the old app), bundled in `app/assets/fonts` so it works offline; other Bangla text falls back to Nirmala UI.
