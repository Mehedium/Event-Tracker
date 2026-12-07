# Event Tracker (PMCET)

A small Windows app for logging service incidents per shop: what happened, every follow-up, and when it was resolved.
It is a single Rust exe (egui), with no WebView and no web front end. It reads the same `tracker.db` as the old Python app and v2.0.0, so existing data carries over untouched.

## Using it

- **New entry**: `Ctrl+N`, pick or type a shop, write the note, `Enter` saves (`Shift+Enter` for a new line).
- **Follow-ups**: click a note chip or `+` on a row; double-click an update to edit it.
- **Done / Reopen** on each row. Done shows an Undo for a few seconds.
- Keyboard: `↑`/`↓` move, `Enter` marks done, `Space` ticks, `Delete` deletes (press `Delete` again to confirm), `Ctrl+A` ticks all, `Esc` clears.
- **History** keeps every resolve, reopen, edit and delete for 60 days.
- **Backup & export**: CSV, JSON, a copy of the database, import JSON, restore a backup.
- **Settings** (gear icon): the business name shown in the window title and the top bar. Blank shows "Event Tracker".

## Installing on a PC

1. Download `PMCET-Single-win64.exe` from the latest release.
2. Put it in its own folder (for example `C:\PMCET`) and rename it to `EventTracker.exe`.
3. Run it. `tracker.db` is created next to it.

**Upgrading an old (Python) install:** open the old app and use its update button, or replace the old `EventTracker.exe` with the new one. `tracker.db` stays where it is and opens as before.

After that the app updates itself: it checks GitHub at startup and offers new versions in the Updates dialog.

## Where the data lives

- `tracker.db` next to `EventTracker.exe` (same as the old app).
- If that folder can't be written to (for example under `Program Files`): `%LOCALAPPDATA%\PMCET\tracker.db`.
- `PMCET_DATA_DIR` (environment variable) overrides both.
- Backups go to a `backups` folder beside the database. Before every update the app writes `tracker_pre_update_v<version>_<time>.db` there and keeps the last 10.

## Updates and data safety

When an update is installed the app:

1. downloads the new exe and checks its SHA-256 against the release;
2. flushes the database and writes a pre-update backup;
3. blocks all further writes;
4. swaps the exe (the old one is kept as `EventTracker.old.exe` until the new one has started) and restarts.

The database file is never replaced or moved by an update. Schema changes are additive only and run once on start (`PRAGMA user_version`).

## Updates need no setup

The repo is public, so installed apps read its releases anonymously: no token, nothing to set up on the PCs. A `GITHUB_TOKEN` in the environment is used if present (only to lift GitHub's rate limit on a dev machine).

## Releasing a new version

```powershell
.\scripts\release.ps1 2.1.0
```

This bumps `app/Cargo.toml` and `app/Cargo.lock`, runs clippy and the tests (`-SkipChecks` skips them), commits, tags `v2.1.0` and pushes. GitHub Actions builds and publishes:

- `PMCET-Single-win64.exe`: the app;
- `PMCET-Portable-win64.zip`: the same exe zipped (lets old Python installs update themselves);
- `SHA256SUMS.txt`.

Write the release notes on the GitHub release page; the app shows them in the Updates dialog.

## Developing

Needs Rust stable and the MSVC build tools (Windows SDK). No Node.

```powershell
cd app
cargo run                                   # debug build
cargo build --release                       # app/target/release/EventTracker.exe
cargo clippy --all-targets -- -D warnings
cargo test                                  # database and updater tests
```

The tests run the database layer against copies of real `tracker.db` files in `app/tests/fixtures/`.
`PMCET_LEGACY_DB` points them at another copy. Set `PMCET_DATA_DIR` to run the app on a scratch database.

`PARITY.md` lists every behaviour of v2.0.0 the pure-Rust build keeps, and the few differences.

## Firestore portal (optional, hidden)

A generic module (`app/src/portal/`) adds two pages, **Add sale** and **Warranty log**, that read and write a Firestore project over its REST API. Nothing project-specific is compiled in, and the module stays hidden unless it is turned on:

1. Settings → click the version number five times. A "Firestore portal" section appears.
2. Enter the project ID, the web API key, and a Google OAuth client of type **Desktop app** from the same Google Cloud project (client ID and secret).
3. Turn on "Firestore portal pages" and **Sign in with Google**. The browser opens once; the sign-in is saved in Windows Credential Manager.

It expects the collections `sales`, `product_tracker`, `shops` and `audit_log`, and the account must be allowed by the project's security rules. A local copy is kept in `portal_cache.db` beside `tracker.db` (never inside it).

## License

MIT, see `LICENSE`.
