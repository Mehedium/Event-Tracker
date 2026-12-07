# Bug queue

Found while testing. Fixed in batches.

## Open

Queued 2026-12-07 from testing 2.1.0.

**Add sale**
1. **Field order and no auto-fill.** Boxes are Sale, Profit, Cost (in that order). Each is typed by hand; none fills in from the others.
2. **Save button full width** of the form row (the space under the margin bar), not a small button at the right.
3. **Optical balance.** The form sits high and off-centre in a mostly empty page; balance it against the date row and the "No sale yet" chips.
4. **Saving is slow** (seconds before the form clears). Seen offline: the same-day check waits for the network before the save starts. Check it with the server connected too; save without waiting where possible.

**Warranty log**
5. **SN gets its own column** where Note is now; Note moves to where the SN line is (under the item name).
6. **Shop pills all the same width**, whatever the name length.
7. **Sold / Returned tinted**: green and red tint or gradient on the active one so marked rows stand apart from unmarked ones.
8. **Date and time picker** in Add item / Edit item instead of the typed "YYYY-MM-DD HH:MM" field. Defaults to the current date and time.
9. **Confirm before delete.**
10. **Confirm switching Sold ↔ Returned** (either direction).
11. **Honest status toasts** for every action, reporting what the database actually did: "#2051 marked as sold", "#2051 unmarked", "#2051 deleted", and the real error if it failed or was only queued.

**Everywhere**
12. **Page tab order:** Add sale, Warranty log, Events (Add sale leftmost, Warranty log in the middle).
13. **Tinted toasts by kind:** green for done/affirmative, red for deletions, grey for neutral, as a tint or gradient. Must look right in light and dark themes (asked for explicitly, so this overrides the general "plain card" rule).

## Queued changes: going public

Decided 2026-12-07. Items 1–8 done 2026-12-07 (fresh single-commit history force-pushed, tags v1.0.0/v2.0.0 re-pointed at it, repo public); 9 done: v2.1.0 published 2026-12-07 from GitHub Actions; v2.0.0 installs find it anonymously (same repo and asset names). The repo goes public with a fresh history so updates need no token.

1. **"PM Computers" out of the UI.** Add a "Business name" field in Settings (stored in settings, not the db), shown in the window title and top bar. Blank shows "Event Tracker". Keep "PMCET" everywhere it is: internal names, release asset names, the repo name, and the settings folder `com.pmcomputers.eventtracker` (not visible to users).
2. **No default shops.** New databases start empty instead of Real View, Reliable Bazar, Confident, PM Computers. Existing databases keep their shops. Update the tests and `scripts/seed_test_data.py` to match.
3. **Keep the current logo and icon** as they are.
4. **Remove the token.** Remove the baked token from `build.rs` and the token field in the Updates dialog. Remove the `PMCET_UPDATE_TOKEN` secret check from CI. Keep the anonymous GitHub check. Rewrite the README "One-time setup for the private repo" section.
5. **Delete the old Tauri/React version:** `src/`, `src-tauri/`, `node_modules/`, `dist/`, `public/`, `index.html`, `package*.json`, `tsconfig.json`, `vite.config.ts`. Remove its mentions from README, HANDOVER and PARITY.
6. **Add a license** (MIT unless decided otherwise).
7. **Make the docs generic.** Remove machine paths such as `Y:/dev/cargo` from HANDOVER.
8. **Fresh history.** Publish everything as a single new commit, with no earlier commits, force-pushed to `Mehedium/Event-Tracker`. Recreate the release tags (the old ones point at the deleted history). Then make the repo public. The author name stays visible, which is fine.
   **Push quietly:** this PC has two GitHub accounts, so Git Credential Manager asks which one to use. Pin the account in the remote URL (`https://Mehedium@github.com/Mehedium/Event-Tracker.git`) or set `credential.https://github.com.username = Mehedium` in this repo's config, so pushes go out without the account picker. Don't ask before routine pushes. Only the one-time history replacement needs a yes.
9. **First release on the public repo.** Check that a v2.0.0 install still finds and installs it (same repo and asset names, no token).

## Shop portal pages (owner only)

Built 2026-12-07 (`app/src/portal/`, `app/src/ui/{sales,warranty,portal_ui,settings_dlg}.rs`). Not yet tried
against the live project: it needs a Google OAuth client of type "Desktop app" in that project (Settings asks
for its ID and secret). Still to do: rename "Product tracker" to "Warranty log" on the web.

Add sale and Product tracking pages inside the app, reading and writing the same Firestore as pmcwork.github.io (`Y:\stuff\PMC DASHBOARD`, project `pmc-tracker-d8b38`). Checked 2026-12-07: viable.

- **Hidden and generic.** A single exe with a hidden switch in Settings (e.g. click the version 5 times). Nothing PMC-specific is compiled in: the Firebase project id and web API key are entered once at setup and kept in settings. The public repo shows only a generic "Firestore portal" module; downloaders never see it.
- **Sign-in once.** Google sign-in through the browser (loopback OAuth) using an account already in the Firestore rules. The refresh token goes in Windows Credential Manager (`wincred.rs`). No sign-in again after that.
- **Firestore over REST** with `reqwest`, which is already a dependency. No SDK.
- **Local cache** in a separate `portal_cache.db`, never in `tracker.db` (that has to stay compatible with the old app). Reads come from the cache.
- **Delta sync through `audit_log`.** Every portal write to `sales` / `product_tracker` writes an `audit_log` row (`entityType` sale|product, `entityId`, `action`, `timestampMillis`). On open, query `audit_log where timestampMillis > lastSync`, then re-fetch only the docs it names and drop deleted ones. The first sync is a one-time full read (about 1,400 sales and 800 products). `logAudit` in the portal is best-effort, so add a "Refresh all" action and a weekly full resync to repair any drift.
- **Writes match the portal exactly.** Sales: `date, sale, cost, profit, profitPct, enteredBy, createdAt`. Products: `trackNum, desc, shop, sn, note, status, dateISO, dateLabel, timeLabel, enteredBy, soldAtMillis, createdAt, createdAtMillis`. Each write also adds the `audit_log` row the portal writes, so the portal's history and the delta sync both see it.
- **Applying changes made elsewhere:** for each new `audit_log` row: create/update → fetch that one doc by id and replace the cached copy; delete → remove it from the cache (no read). Several rows for the same doc → one fetch. Query on the server `timestamp` field (not the device clock's `timestampMillis`) with a 10-minute overlap, de-duplicated by audit id. Skip rows for writes the app made itself.
- **Editing safely:** run a delta sync before opening an edit. Save with Firestore's `updateTime` precondition. If the portal changed the doc in the meantime, refuse the save, show the newer version and let the user re-apply. A doc deleted elsewhere → "This entry was deleted on the web", nothing written.
- **Same-day sale already exists:** the portal allows more than one sale per date and adds them together in totals, so a second entry counts twice. Before saving, sync, then check the cache for that date. If one exists, show its numbers and offer **Edit that entry** (update, 1 write + audit) or **Add as a separate entry**. Decided 2026-12-07: warn, never block.
- **When it syncs (no constant polling):** on app start, on opening a portal page, before every save or edit, and when the window regains focus if the last sync was more than 5 minutes ago. Each sync costs about 1 read plus the changed docs.
- **Refresh button:** a small icon-only button (the app's existing icon-button style) at the right end of the portal pages' control row. It spins while syncing. Tooltip: "Synced 3 min ago". If a sync fails, the icon turns muted red and the tooltip gives the reason. Shift+click does a full resync (replaces the separate "Refresh all" action). No text label, no status line.
- **Next product number:** taken from the cache, then confirmed with one query (`trackNum == n`) before writing, so two devices don't take the same number.
- **Offline:** queue writes locally and send them when back online.
- **Pages:** Add sale (date, sale, cost, profit, margin, warning for missing days). Product tracking (search, shop filter with the portal's alias map from `productHelpers.js`, add, edit, mark sold/returned, delete).
- **Build trigger:** the user will say "build every functionality". Then build everything in this section in one pass, following the `native-ui-playbook` skill (load it first).
- **Name:** the product tracking page is called **Warranty log** in the app. Later rename it on the web too (`Y:\stuff\PMC DASHBOARD`: sidebar/nav label, page title, toasts). Keep the Firestore collection `product_tracker` as is.
- **Look and feel (both pages, top-notch UX):**
  - Frosted-glass surfaces for the page's panels and the edit/confirm sheets (playbook frosted glass), matching the current theme and dark/light mode. Plain glass: no colored edge stripes or tinted corners.
  - Add sale: as you type sale, cost and profit, the margin and the cost/profit split animate smoothly to the new values (eased roll, not jumpy). Typing any two of sale/cost/profit fills in the third.
  - Rewarding save: on a successful sale, a short, tasteful celebration that fits the theme (e.g. the saved figures settle into place with a soft glow or confetti-light burst, a few hundred ms). Then an undo toast. Calm, not flashy. It respects "reduce motion".
  - Warranty log: entrance cascade for rows, skeleton shimmer while the first sync runs, an instant optimistic status change (sold/returned/unmarked) with undo, and quick add/edit where Enter saves and Esc cancels, with keyboard throughout.
  - The same-day warning sheet and the conflict sheet use the same glass sheet style.
  - Keep the user's UI rules: no giant hero numbers, no explainer subtitles, no repeated info, compact one-row controls. The animations make the numbers feel alive at normal size.
- **Budget:** after the first sync, opening the app costs about 1 read plus one per changed doc. A sale costs 2 writes.

## Fixed

- 2026-12-07 Follow-ups couldn't be edited: the row's click area sat on top of the inline editor and took its clicks (and focus). It now takes no clicks while editing.
- 2026-12-07 Table: Date/time column and header centered.
- 2026-12-07 Table: Shop column and header centered.
- 2026-12-07 Follow-up editor: Cancel/Save sat far below the text box (centered in a 400 px area). Now right under it.
- 2026-12-07 Warranty log: status filter read just "All" (now "Any status"); item, note and shop tooltips repeated the visible text (now only when it is cut off).
- 2026-12-07 Top bar title on two rows (business name above "Event Tracker"; one centered row when blank). Business name is in the new Settings dialog (gear icon).
