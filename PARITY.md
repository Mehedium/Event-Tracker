# PMCET behaviour checklist: v2.0.0 → pure Rust (egui)

Audit of the v2.0.0 release (a WebView build, since removed from the repo). Every item below is a behaviour of the
current app that the pure-Rust build must keep. `[x]` = verified in the new build
(run side by side with the v2.0.0 build, or by the DB tests on copies of real `tracker.db` files),
`[c]` = checked by reading the ported code against the v2.0.0 code and by unit tests, but not
exercised live (it needs a newer release, a broken install, Credential Manager writes or a native
file dialog), `[~]` = matched with a listed deviation (see the end).

Sources: the v2.0.0 code, `.github/workflows/release.yml`, `scripts/release.ps1`, `README.md`, `HANDOVER.md`.

Changed since, for the public repo: no update token (updates check GitHub anonymously, the
token field is gone), new databases start with no shops, and the top bar shows
the business name from Settings (blank: "Event Tracker") instead of "PM Computers". The window
title stays "PMCET" for every install.

---

## 1. Process, startup, window

- [x] 1.1 Exe name `PMCET.exe` (was `EventTracker.exe`; existing installs keep their name through updates); window title `PMCET`; Windows GUI subsystem in release (no console).
- [~] 1.2 Startup order: wait for predecessor (`--after=<pid>`, ≤ 20 s) → resolve paths → delete `<stem>.old.exe` / `<stem>.new.exe` leftovers (background, retried 20× every 500 ms) → open DB → take update marker → single-instance check → window. → D1
- [x] 1.3 DB open failure → native error message box "Couldn't open the database at <path>:\n\n<error>", title `PMCET`, then exit.
- [c] 1.4 Startup failure of the UI → message box "PMCET couldn't start:\n\n<error>".
- [x] 1.5 Single instance: a second launch focuses (un-minimizes, shows, focuses) the running window and exits.
- [x] 1.6 Window: 1220×780 default, min 940×600, centred on first run, never shows a wrong-theme flash (window appears after the first frame with data; 3 s fallback).
- [x] 1.7 Window size, position and maximized state persisted across runs (tauri-plugin-window-state: SIZE | POSITION | MAXIMIZED).
- [x] 1.8 Close: WAL checkpoint (`PRAGMA wal_checkpoint(TRUNCATE)`) if the DB isn't busy.
- [x] 1.9 Title bar follows the app theme (dark title bar in dark theme).
- [x] 1.10 Window icon and exe icon: PMCET logo (`app/assets/icon.ico`).
- [c] 1.11 Drag-and-drop onto the window does nothing (`dragDropEnabled: false`).

## 2. Paths and data location

- [x] 2.1 `tracker.db` beside the exe if it exists there or the folder is writable (probe file `.pmcet_write_probe_<pid>`).
- [c] 2.2 Otherwise `%LOCALAPPDATA%\PMCET\tracker.db` (temp dir if LOCALAPPDATA missing).
- [x] 2.3 `PMCET_DATA_DIR` overrides both. Data dir is created if missing.
- [c] 2.4 Backups in `<data>/backups`; update marker `<data>/.pmcet_updated.json` (also read from exe dir, for old Python installs).

## 3. Database (must stay byte-compatible)

- [x] 3.1 SQLite, WAL, `synchronous=NORMAL`, `foreign_keys=ON`, `busy_timeout=5000`.
- [x] 3.2 Tables/columns/indexes exactly as v2.0.0 (`shops`, `events`, `activity_history`; `idx_events_shop|status|datetime`, `idx_history_timestamp|action`). `shops.name` UNIQUE COLLATE NOCASE.
- [x] 3.3 Empty `shops` table → seed Real View `#1D4ED8`, Reliable Bazar `#DC2626`, Confident `#C2410C`, PM Computers `#6D28D9`.
- [x] 3.4 `in_progress` status normalized to `pending` on every open.
- [x] 3.5 `PRAGMA user_version`: set to 1 if lower; newer than 1 logged and left alone. Additive migrations only.
- [x] 3.6 Timestamps: naive local `YYYY-MM-DDTHH:MM:SS.ffffff`.
- [x] 3.7 `notes`: plain text or JSON `[{"text","time"}]`; also bare strings and objects missing `time` (use event datetime); `[not json]` stays plain text. Writes always JSON; empty list writes `""`.
- [x] 3.8 Snapshot: events joined with shop, ordered `datetime DESC`; shops with `total_events`, `pending_events`, `last_event_at`, ordered by name NOCASE.
- [x] 3.9 Shop colour for new shops: first unused colour of the 20-colour palette (case-insensitive), else `palette[count % 20]`.
- [x] 3.10 Shop lookup by name is case-insensitive (COLLATE NOCASE); unknown name creates the shop.
- [x] 3.11 History pruned (> 60 days) each time History opens; history query `ORDER BY timestamp DESC LIMIT 1000`.
- [x] 3.12 History rows written: resolve (`resolved`, "Marked as resolved"), reopen (`reopened`, "Reopened"), delete (`deleted`, "Deleted (was <status>)"), shop delete (`deleted`, "Shop deleted (was <status>)" per entry), add/edit/delete update (`updated`, "Added update #n" / "Edited update #n" / "Deleted update #n", notes = that update's text).
- [x] 3.13 `set_status` skips missing ids and unchanged statuses; returns the history ids written.
- [x] 3.14 `undo_status` restores status (resolved_at = now if resolved, else NULL), updated_at = now, deletes its history row (`id` AND `event_id` match).
- [x] 3.15 `change_shop` sets `updated_at`; no history row.
- [x] 3.16 `edit_entry` with unchanged text is a no-op (no history row).

### Validation messages (shown verbatim in toasts / field errors)

- [x] 3.17 Add entry with empty notes: "Write a note first." · empty shop: "Pick a shop."
- [x] 3.18 Add update empty: "Write an update first." · edit to empty: "An update can't be empty." · missing index: "That update no longer exists." · missing event: "That entry no longer exists."
- [x] 3.19 Shop name empty: "Shop name can't be empty." · duplicate: "“<name>” already exists." · bad colour: "That colour isn't valid." (valid = `#RRGGBB`).
- [c] 3.20 Unknown status: "Unknown status." · writes while updating: "An update is being installed." · lock poisoned: "Database is busy."

## 4. Export, import, backup, restore

- [x] 4.1 CSV export: default name `event_tracker_<YYYYmmdd_HHMMSS>.csv`; header `ID,Date/Time,Shop,Notes,Status,Resolved At`; rows oldest first; notes = update texts joined with ` | `.
- [x] 4.2 JSON export: `event_tracker_<stamp>.json`; pretty JSON `{"version":"2.0","exported_at","shops":[{id,name,color,created_at}],"events":[{id,datetime,shop,notes,status,resolved_at}]}`, events newest first, `notes` raw column.
- [x] 4.3 DB copy: `tracker_backup_<stamp>.db` via SQLite online backup; overwrites an existing file.
- [x] 4.4 Import JSON: strips BOM; invalid → "That file isn't a valid JSON export."; `shops` as strings or objects (valid colour kept, else next palette colour); `events` or legacy `entries`; skip rows with empty shop; `status == "resolved"` or `resolved: true`; `resolved_at` defaults to datetime; duplicate = same shop + notes + datetime; returns count added.
- [x] 4.5 Restore: file must open read-only and contain `events` and `shops` tables, else "That file isn't a database." / "That file isn't an Event Tracker database."; current data saved to `backups/tracker_before_restore_<stamp>.db` first; then online restore and re-init (seed, normalize, migrate).
- [c] 4.6 File dialogs: save dialogs with suggested name and a single filter (CSV / JSON / SQLite database); open dialogs filtered (JSON `*.json`; SQLite database `*.db;*.sqlite`). Cancel = nothing happens.
- [c] 4.7 All of the above run off the UI thread; buttons in the dialog disabled while one runs.

## 5. Updater (contract with installed v1/v2 apps)

- [x] 5.1 Repo slug baked at build (`PMCET_REPO`, default `Mehedium/Event-Tracker`); token baked XOR-scrambled with key `pmcet-event-tracker-update-key` from `PMCET_UPDATE_TOKEN`.
- [c] 5.2 Token order: Credential Manager `PMCET:github_token` → baked → env `PMCET_GITHUB_TOKEN`, `GITHUB_TOKEN`, `GH_TOKEN` → Credential Manager `git:https://github.com` (UTF-16 or UTF-8 blob) → anonymous.
- [c] 5.3 Check: `GET /repos/<slug>/releases/latest`, headers `Accept: application/vnd.github+json`, `X-GitHub-Api-Version: 2022-11-28`, UA `PMCET-Event-Tracker/<version>`, 10 s connect, 20 s timeout, no auto redirects.
- [c] 5.4 Check outcomes: 200 → `available` if newer else `upToDate`; 404 with token + repo visible → `noReleases`; 403 with `x-ratelimit-remaining: 0` → "GitHub's rate limit was reached. Try again in an hour."; 401/403/404 → next token; other → "GitHub answered <code>."; connect/timeout → "Can't reach GitHub. Check the internet connection."; bad JSON → "Unexpected answer from GitHub: <e>"; none worked → `needsAuth`.
- [x] 5.5 `newer()` semver-ish (strip v, drop `-`/`+` suffix, pad with zeros).
- [x] 5.6 Asset names unchanged: `PMCET-Single-win64.exe`, `PMCET-Portable-win64.zip` (exe only), `SHA256SUMS.txt`.
- [c] 5.7 Download via API asset URL with `Accept: application/octet-stream`; redirects followed by hand (≤ 5), Authorization dropped off `api.github.com`; streamed to `<stem>.new.exe` while hashing; progress every 120 ms + final.
- [c] 5.8 Verify: asset `digest` (`sha256:`) or `SHA256SUMS.txt` line; plus `MZ` header; mismatch deletes the file: "The download didn't match its checksum, so it wasn't installed."
- [c] 5.9 Errors: "Check for updates first.", "Release <tag> has no PMCET-Single-win64.exe.", "The release has no checksum, so it can't be verified.", "The release's checksum list doesn't include the app.", "The app's folder can't be written to (<dir>). Move the app to a folder you own.", "An update is already being installed.", download errors.
- [c] 5.10 Pre-swap: WAL checkpoint, backup `backups/tracker_pre_update_v<current>_<stamp>.db`, keep newest 10 `tracker_pre_update_*.db` by mtime; then `frozen = true` (every write refused) with no write able to land in between.
- [c] 5.11 Swap: rename running exe → `<stem>.old.exe`, new → exe name (rollback on failure); write marker `{"from","to","backup","updated_at"}`; start new exe `--after=<pid>` in exe dir (rollback + remove marker on failure); exit. On failure `frozen = false`.
- [x] 5.12 After an update: marker read & deleted on start (BOM tolerated); toast "Updated to version X" (success).
- [c] 5.13 Token save: trims; empty → "Paste a token first."; stored as UTF-8 generic credential, user `PMCET`, persist local machine; then re-check. Clear token deletes it, then re-check.
- [c] 5.14 `canInstall` = exe dir writable. Release page opener accepts only `https://github.com/` URLs.

## 6. Theme and look

- [x] 6.1 Light (default) and dark; persisted (`pmcet.theme`), applied before first paint; toggled by the top bar button.
- [x] 6.2 Palette: tokens.css "Porcelain" light / dark values with the PM blue accent (`data-accent="custom"`: light `#2563eb` solid `#2563eb` hover `#1d4ed8`; dark `#60a5fa` solid `#3b82f6` hover `#4f8ff7`).
- [x] 6.3 Canvas: `bg-canvas` (#e6e8ee light / #07080b dark) with the static 7-blob colour field (shop palette) + main panel frosted tint (light rgb(251 251 253/.74), dark rgb(13 14 19/.72)), radius 12, 8 px gutter.
- [~] 6.4 Fonts: Inter (13 px base, weights 400/500/600, tabular digits for numbers), Bangla day names in Anek Bangla 14 px/500; other Bangla text in Nirmala UI. → D2
- [x] 6.5 Icons: Lucide paths (24 grid, 1.75 stroke, round caps); logo: 3×3 rounded squares with navy / blue-teal / amber gradients.
- [~] 6.6 Tooltips after 500 ms hover (inverse surface, 12 px medium, optional key cap), above the element (below if < 48 px from the top), clamped to the window; hidden on mouse down / wheel / blur. → D3
- [x] 6.7 Modals: scrim (light rgb(20 24 36/.28), dark rgb(3 4 8/.55)), radius 16, glass-strong tint, header 18 px title + close (×, tooltip "Close" Esc), body padding 8/20/16, footer with divider and slight shade; fade + rise 8 px + scale .985 in 220 ms; scrim click closes.
- [x] 6.8 Toasts: bottom-right stack (16 px margins), max 4, min width 320, max 520, icon (✓ success / × error), title + body, optional action button, close ×; durations 3.5 s, 5 s with action, 8 s error (or explicit); pause on hover (resume ≥ 0.8 s); identical toasts without action replace each other.

## 7. Top bar

- [x] 7.1 Height 52; logo 22 px + "PM Computers Event Tracker" (14 px semibold); name hidden below 1080 px width.
- [~] 7.2 Shop filter button: "All shops" or the picked shop's pill, chevron; popover (260 wide, list max 320) with "All shops" + shops that have entries. → D4
- [x] 7.3 Sort button: "Newest first" / "Oldest first" / "By shop"; popover (180 wide) with check mark on the current one.
- [x] 7.4 "Reset" ghost button shown only when filter ≠ all or sort ≠ newest; resets both.
- [x] 7.5 Tool buttons (34 px, tooltips): History, Shops, Backup & export, Theme ("Dark theme"/"Light theme", moon/sun), Updates (download icon; tooltip "Update available" + accent dot when one is available).
- [x] 7.6 Primary "New entry" button (+), tooltip "New entry" with key cap "Ctrl N".
- [x] 7.7 Narrow (< 760): top bar wraps, filters on their own row, New entry becomes icon-only.

## 8. Main table

- [x] 8.1 Virtualized, fixed row height 46, header 32; columns `28 34 96 104 148 1fr 176` px (checkbox, #, Day, Date & time, Shop, Notes, buttons).
- [x] 8.2 Header: select-all checkbox (empty / mixed shows + / all shows ✓), "#", "Day" (centred), "Date & time", "Shop", "Notes".
- [x] 8.3 Row number = position in the current view (1-based); used as "#n" in titles and toasts.
- [x] 8.4 Day: Bangla weekday (রবিবার … শনিবার) of the entry's local date; Date: `DD Mon YY` + time `hh:mm AM/PM` (12 h, zero-padded hour) in tertiary 11 px.
- [x] 8.5 Shop pill: fixed 128 px wide in rows, 22 px tall, radius 6, 12 px semibold; light: shop colour text on 12 % tint with 22 % inset ring; dark: text mixed 45 % with white, 26 % tint, 40 % ring.
- [x] 8.6 Notes: one chip per update (max 4, fewer as the Notes column narrows: `floor((w-40)/120)`, ≥ 1); chip 26 tall, min 72 / max 240 (single chip: full width), truncated with tooltip of the full text; "+N" button for the rest.
- [x] 8.7 Chip click → entry dialog; chip double-click → entry dialog with that update in edit mode; chip × (on hover) → delete that update (toast "Update n deleted").
- [x] 8.8 Row buttons: + (Add update → entry dialog, focus the add field), Done (green, tooltip "Mark resolved" Enter) or Reopen (undo icon), trash (tooltip "Delete" Del).
- [x] 8.9 Row states: hover tint; highlighted (selected tint + 1 px ring); checked (selected tint, checkbox visible); resolved rows dim Day/Date/Notes/Shop to 55 % (notes 80 % on hover/highlight); inset dividers hidden next to highlighted/checked/hovered rows and above row 1.
- [x] 8.10 Checkbox hidden until row hover, row checked, or any row checked.
- [x] 8.11 Mouse down on a row (not on a button/chip) highlights it; double-click opens the entry dialog.
- [x] 8.12 Highlighted row kept in view when it moves (scroll "auto").
- [c] 8.13 New rows (not present at first render) get the new-row animation.
- [x] 8.14 Empty DB: "No entries yet" + primary "New entry" button, centred.
- [x] 8.15 Filter: by shop id; sort newest (datetime desc), oldest (asc), by shop (name NOCASE, then newest).
- [x] 8.16 Snapshot refresh drops highlight/checks for vanished ids and resets the shop filter if that shop has no entries left.
- [x] 8.17 Narrow (< 760): columns `24 0 0 76 ≤96 1fr 68`, # and Day hidden, + button hidden, chips fill, "+N" hidden, Done/Reopen icon-only.

## 9. Selection bar

- [x] 9.1 Appears (pop-in) bottom-centre when ≥ 1 row ticked: "<n> selected", Done (only if any ticked row is pending; resolves those), Delete (danger), × clear (tooltip "Clear selection" Esc).

## 10. Keyboard

- [x] 10.1 `Ctrl+N`: new entry (only when no dialog/confirm is open), works even from a text field.
- [x] 10.2 With no dialog and focus not in a text field/popover: `↓` / `↑` move highlight (↑ with none starts at row 1), `Home` / `End`.
- [x] 10.3 `Enter`: pending → resolve (with Undo toast); resolved → open entry dialog.
- [x] 10.4 `Space`: tick/untick highlighted row.
- [x] 10.5 `Delete`: ask to delete ticked rows, else the highlighted row.
- [x] 10.6 `Esc`: clear ticks, else clear highlight.
- [x] 10.7 `Ctrl+A`: tick all visible rows.
- [x] 10.8 Confirm dialog: `Enter` confirms; for danger confirms `Delete` also confirms (press Delete twice); key repeat ignored.
- [~] 10.9 Modals: `Esc` closes (popover first, then dialog); `Tab`/`Shift+Tab` cycle inside the dialog; focus returns to the previous element on close; first `data-autofocus`/input focused on open. → D5
- [x] 10.10 Shop list: `↓`/`↑` move, `Enter` picks; hover moves the active row.
- [x] 10.11 New entry notes: `Enter` saves, `Shift+Enter` new line. Entry dialog: add field `Enter` adds; edit textarea `Enter` saves, `Shift+Enter` newline, `Esc` cancels edit only. Shops: name field `Enter` adds; rename `Enter` saves, `Esc` cancels, blur saves. Token field `Enter` saves.

## 11. Actions and toasts

- [x] 11.1 Resolve → toast "#n resolved" (success) with Undo (undo restores pending and removes the history row).
- [x] 11.2 Reopen → toast "#n reopened".
- [x] 11.3 Batch Done → "<n> resolved" (success), ticks cleared.
- [x] 11.4 Delete ask: "Delete #n?" or "Delete <n> entries?" → button "Delete" → toast "Deleted" / "<n> deleted", body "Kept in History for 60 days"; ticks cleared.
- [x] 11.5 Save new entry → toast "Saved" (success), new row highlighted.
- [x] 11.6 Failures → error toast with title ("Couldn't save", "Couldn't add the update", "Couldn't save the update", "Couldn't delete the update", "Couldn't save the shop", "Couldn't load History", "Couldn't save the file", "Couldn't import", "Couldn't restore", "Couldn't check for updates", "Couldn't save the token", "That didn't work") and the backend message as body.
- [c] 11.7 Bootstrap failure → error toast "Couldn't open the data" (60 s).
- [x] 11.8 "#n" falls back to "Entry" when the row isn't in the current view.

## 12. New entry dialog (width 500)

- [x] 12.1 Title "New entry"; Shop field = searchable shop list (most used first, then most recent, then name), "Add “x”" when the typed name doesn't exist (case-insensitive), list max 248; "No shop matches" when empty.
- [~] 12.2 After picking: field shows the shop pill + chevron (tooltip "Change shop"; click goes back to the list); Notes textarea (8 rows) appears and gets focus; a new shop shows a tertiary-colour pill. → D6
- [x] 12.3 Save disabled until a shop is picked or while saving; empty notes → red ring + "Write a note first" under the field; typing clears it.
- [x] 12.4 Footer: Cancel, Save (tooltip "Save" Enter). State reset every time it opens.

## 13. Entry dialog (width 620)

- [x] 13.1 Title "#n" (or "Entry") + shop switch (pill + chevron, tooltip "Change shop") → popover shop list (280 wide, list 260, allow create) → confirm "Move #n to <shop>?" (button "Move", not danger) → change shop. Picking the current shop does nothing.
- [x] 13.2 Timeline (max height min(52vh, 460), scrolls): each update shows number badge, date-time "DD Mon YY, hh:mm AM", text (selectable, wraps, keeps newlines); hover shows Edit (pencil) and Delete (trash) tools; double-click edits.
- [~] 13.3 Inline edit: textarea (3 rows, cursor at end), Cancel, Save (disabled when empty); Enter saves, Shift+Enter newline, Esc cancels; editing row tinted. → D6
- [x] 13.4 "No updates" when the list is empty.
- [x] 13.5 Add row: "Add an update" input + Add (disabled when empty); Enter adds; list scrolls to the new update; input clears.
- [x] 13.6 Opening: from chip double-click → that update in edit mode; from + → focus add field; otherwise focus add field.
- [x] 13.7 Footer: "Resolved <date-time>" (caption) when resolved; Done or Reopen button.
- [c] 13.8 If the entry disappears (deleted elsewhere) the dialog closes.

## 14. Shops dialog (width 500)

- [x] 14.1 Title "Shops"; "New shop name" input + Add (disabled when empty); Enter adds; error shown under the field with red ring, cleared on typing.
- [x] 14.2 Rows sorted by name (case-insensitive): colour swatch (18 px), name (double-click renames), "<n> entry/entries", hover tools Rename (pencil) and Delete (trash). Max height min(56vh, 480), scrolls.
- [x] 14.3 Rename inline: text selected on focus; Enter/blur saves (unchanged or empty = cancel); Esc cancels.
- [c] 14.4 Swatch → popover palette (20 colours, 7 per row, current one ringed) + custom colour picker ("Custom color"); picking saves immediately (custom hex upper-cased).
- [x] 14.5 Delete: "Delete <shop>?" / "Delete <shop> and its entry?" / "Delete <shop> and its <n> entries?" → toast "<shop> deleted" (+ body "Its entries are kept in History for 60 days" if it had entries).

## 15. History dialog (width 700, height min(70vh, 640))

- [x] 15.1 Loads (with pruning) every time it opens; resets tab to All and search to empty.
- [~] 15.2 Segmented tabs All / Resolved / Reopened / Updated / Deleted with counts; search field ("Search") filters by shop name or notes (case-insensitive). → D7
- [x] 15.3 Row: relative time ("Today, hh:mm AM" / "Yesterday, …" / "DD Mon YY, …"), badge (only on All tab; Resolved green, Reopened amber, Updated accent, Deleted red), shop pill (128 px), detail caption (updated: the detail text; deleted: "Was <status>" or "With its shop"), first update text (2 lines max) + " +n" more.
- [x] 15.4 Empty: "Nothing matches" (when searching) / "Nothing here yet".

## 16. Backup & export dialog (width 520)

- [x] 16.1 Rows: Export [CSV] [JSON] · Backup [Save a copy] · Import from JSON [Choose file] · Restore a backup [Choose file] · Data folder <path, mono, truncated, tooltip> [Open].
- [x] 16.2 Toasts: "Saved" + path; "Imported <n> entry/entries" (success) or "Nothing new to import" (info); "Restored" + "Previous data saved as <file name>".
- [c] 16.3 Open data folder in Explorer.

## 17. Updates dialog (width 480)

- [x] 17.1 Opening runs a check (unless installing); status line "Version <current>" + "Checking…" / "Up to date" / "<v> is available" (accent) / "No releases yet" / "Can't reach the update server" / error message.
- [x] 17.2 Available: "Released DD Mon YY", release notes box (scrolls, max 220), "This folder can't be written to, so download the new version from the release page." when it can't self-install.
- [x] 17.3 Footer: "Check at startup" switch (persisted, default on; disabled while installing); primary "Install and restart" (when available + can install) / "Open release page" (available, can't install) / "Check again".
- [c] 17.4 Installing: progress bar + "<x.x> of <y.y>" MB / "Downloading…" / "Restarting…"; dialog can't be closed while installing; failure → error toast "Update failed" + message, progress cleared.
- [c] 17.5 needsAuth: "GitHub access token" field (password, placeholder "github_pat_…") + Save; message shown as field error.
- [c] 17.6 "Remove saved token" ghost button when a saved token exists (not while installing).
- [c] 17.7 Startup check (when enabled) 1.5 s after load, quiet; if available → toast "Version X is available" (8 s) with "View" opening the dialog; top bar dot.
- [x] 17.8 Only one check in flight at a time.

## 18. Confirm dialog (width 400)

- [x] 18.1 Title only (no body), footer Cancel + action button (danger red solid, or primary for "Move"); action button focused.

## 19. Build and release

- [x] 19.1 Single exe, no WebView2.
- [x] 19.2 Workflow on `v*` tags + manual dispatch with tag; checks tag == Cargo version; builds with baked token + repo; packages `PMCET-Single-win64.exe`, `PMCET-Portable-win64.zip` (exe only, named `PMCET.exe`), `SHA256SUMS.txt` (`<hash>  <name>`, LF); creates or updates the release.
- [x] 19.3 `scripts/release.ps1 <version> [-Notes]`: validates version, clean tree, higher than current; bumps Cargo.toml + Cargo.lock; commit "Release v<ver>"; annotated tag; push.
- [~] 19.4 Fix the failing v2.0.0 CI run. → D8

## 20. Tests

- [x] 20.1 `parses_every_legacy_notes_shape`, `entries_round_trip_and_history`, `json_export_import_and_restore`, `opens_legacy_python_database` (`PMCET_LEGACY_DB`), `versions_compare`.
- [x] 20.2 New: DB layer tests against a copy of a real `tracker.db`.

---

## Deviations

Things that could not be matched exactly, or that differ on purpose. Nothing else was changed.

- **D1 Startup order.** The single-instance check runs before the database opens (v2.0.0 opened
  the DB first, then its single-instance plugin ran). A second launch now never touches the DB.
  Everything else in 1.2 keeps its order.
- **D2 Letter-spacing.** egui has no letter-spacing, so the CSS `letter-spacing` values are
  ignored. The visible effect is the brand name, about 5 px wider. Fonts, sizes and weights match.
- **D3 Tooltips.** The chip text and the data-folder path used the browser's native `title`
  tooltip. They now use the app's own styled tooltip (same delay), as everything else already did.
- **D4 Filter chevron.** The chevron in the shop filter and sort buttons sits about 1 px
  differently.
- **D5 Dialog focus.** Focus does not return to the previously focused element when a dialog
  closes, and `Tab` uses egui's own order inside the dialog (it still stays inside the dialog
  and cycles). The first field still gets focus on open, and keyboard focus shows the same
  2 px ring as `:focus-visible`.
- **D6 Textareas.** The notes textarea and the inline edit textarea can't be resized by
  dragging their corner.
- **D7 Scrollbars.** Scrollbars float over the content and appear on hover or scroll (History,
  timeline, shops, release notes). In v2.0.0 the History scrollbar was always visible.
- **D8 CI.** There is no access to the logs of the failed v2.0.0 run. Its likely cause is the
  missing `PMCET_UPDATE_TOKEN` secret, which the release job requires. The workflow now has a
  `check` job (clippy, tests) that runs on every push without the secret. The release job still
  stops with a clear message when the secret is missing or can't read releases, because a release
  built without it would leave installs unable to update.

Differences that are not visible:

- **Table.** The table is a custom virtualized table, not `egui_extras::TableBuilder`. It only
  builds visible rows, and it needed the v2.0.0 row layout (inset dividers, hover-only checkbox,
  chip overflow, narrow layout) that `egui_extras` can't draw.
- **Exe size.** 13.7 MB against 5.6 MB for the v2.0.0 exe (the bundled Inter and Anek Bangla fonts,
  the glow renderer plus a wgpu fallback, and a static CRT). There is no WebView2 dependency;
  the exe imports only Windows system DLLs.
- **Accessibility.** Buttons, checkboxes and switches carry labels for screen readers. Other
  elements expose less than the HTML did.
