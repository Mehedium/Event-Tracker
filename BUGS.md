# Bug queue

Found while testing. Fixed in batches.

## Open

Items 1–23 (queued 2026-12-07/08) shipped in **v2.2.0** (2026-12-08), released with the user's approval. The app's name outside the app is **PMCET** for every install.

Items 24–31 (queued 2026-12-08) shipped in **v2.3.0** (2026-12-08), listed under Fixed.

Items 32–37 (queued 2026-12-12) shipped in **v2.4.0** (2026-12-12), listed under Fixed.

**Testing aids (development only)**
- **Demo mode:** `PMCET_DEMO=1` turns the portal pages on without Firestore. They read and write `portal_demo.db` beside `tracker.db`, seeded once with 14 shops, about 60 sales, 140 warranty items and 320 prices. Nothing goes over the network. Delete `portal_demo.db` for fresh dummy data.
- **Screenshot runs:** `PMCET_SHOTS=<folder>` plus `PMCET_SHOT_PLAN="name|action,action;…"` set up each named state, save `<name>.png` and quit (actions are listed in `app/src/ui/shots.rs`). Popovers stay open without window focus during a run, and a screenshot run skips the one-copy check, so it works while another copy is open.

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

- 2026-12-12 Price list search looks through every price whatever brand, type or grid group is picked, and matches the price too ("25650", "25,650", "৳25650"). In Grid a search shows the matching prices themselves from every group, each tile labelled brand · type.
- 2026-12-12 Price list: the inline price editor is one box holding the field, a hairline, then Save (faint accent), Edit and Delete; it covers the Updated and tools columns while open. Clicking inside the box keeps typing; clicking away still saves. In Grid the price popover is gone: the clicked tile itself turns into its editor (model, brand · type, price field, Delete, Edit, Save), all inside the square; the face fades out, then the editor fades in; Enter saves, Esc or a click outside closes; small tiles use an icon Save.
- 2026-12-12 Warranty log: Serial is 14 px semibold in the primary text colour, its column wider; on narrow windows the serial leads the line under the item in bold.
- 2026-12-12 Price list: a picked brand or type fills its filter button in the accent tint (the shop-filter style), so the group on screen reads at a glance; on narrow windows rows no longer repeat the picked brand/type under the model.
- 2026-12-12 Every tab row slides its pill: page tabs, Brands | Types, List | Grid, Activity history and the Brands & types dialog, through one helper (`widgets::tab_pill`). The page tabs' slide used to be lost: 0.22 s ease-out on wall time, so a new page's slow first frame swallowed it. Now 0.32 s spring, stepped per frame. Recorded in the native-ui-playbook (motion §5b).
- 2026-12-08 Warranty log sorts like the web tracker (date, then time label compared as text the web's way), so a reused low number such as #2810 sits with its date, not its number. New numbers still take the lowest free one from 2001.
- 2026-12-08 Floating button at each page's bottom right: + on Events (new entry) and Warranty log (add item; the control row's "Add item" button and Events' "New entry" are gone), search on Price list, which glides and stretches into the search box and selects what was searched before (Ctrl+F does the same). Lists keep room under their last row; toasts stack above the button.
- 2026-12-08 Updates keep the portal connection: settings are written atomically and an unreadable settings file is set aside instead of replaced with defaults; settings and portal_cache.db opens retry, the cache waits on a busy lock, and a failed open reconnects on the next sync instead of staying dead until restart.
- 2026-12-08 Page shortcuts Ctrl+E Events, Ctrl+S Add sale, Ctrl+W Warranty log, Ctrl+P Price list (Ctrl+1–4 stay); tab tooltips show them.
- 2026-12-08 Price list: Generic is a brand everywhere (column, grouping, tiles, filter, editor, search, Brands & types); saving Generic writes "" like the web.
- 2026-12-08 Price list: in brand order the current brand name sticks to the list's top edge until the next brand pushes it off.
- 2026-12-08 Settings: the switch is "Portal setup" and only shows or hides Project ID, keys and the account row; the portal keeps working while it is off.
- 2026-12-08 Every page arrives with the Price list's List | Grid cascade (rows 35 ms apart, 0.5 s, 10 px rise), Add sale's form included.
- 2026-12-08 Update checks no longer fail with "rate limit reached": when GitHub's 60-an-hour anonymous API allowance (shared by everything on the connection) is used up, the updater reads the release from the github.com web pages and still verifies the exe against SHA256SUMS.txt.
- 2026-12-08 The app is PMCET outside the app for every install: window and taskbar title, `PMCET.exe` (file description, release zip, demo script) and the sign-in page title. The top bar and the Business name setting stay as they were; existing `EventTracker.exe` installs keep their name through updates.
- 2026-12-08 Price list: an eye button (Ctrl+H) hides every price on the page as •••• (list, grid tiles, price popover); prices show again at every start. While hidden, price fields open empty and leaving one blank keeps the price.
- 2026-12-08 Warranty log: sold rows tint green and returned rows red, so unmarked rows stand out plain; Sold and Returned share one width.
- 2026-12-08 Add sale: boxes are Sale, Profit, Cost, each typed by hand (no auto-fill); Save spans the form; the form sits optically centred with the "No sale yet" chips under it; saving no longer waits for the network (the same-day check answers from a fresh cache, and writes go straight to the queue for a minute after a failed sync).
- 2026-12-08 Warranty log: Serial has its own column with the note under the item; shop pills share one width; active Sold/Returned are tinted green/red; date and time pickers replace the typed field; delete and a straight Sold ↔ Returned switch ask first; toasts say what the database did ("#2051 marked as sold", "#2051 deleted", or "Not sent yet: no connection").
- 2026-12-08 Toasts tinted by kind (green done, red delete, grey neutral) in both themes.
- 2026-12-08 Dark-mode glass edge on every dropdown: even rim, clean corners.
- 2026-12-08 Shop filter: the whole button takes the shop's colour.
- 2026-12-08 A confirm opened from a dialog (shop change while editing) now always opens on top: each opening gets a fresh layer.
- 2026-12-08 Shop manager and Activity history back in the old layout with the current theme.
- 2026-12-08 Page switching: tabs Events, Add sale, Warranty log, Price list; Ctrl+1–4 and Ctrl+Tab; the selected tab's pill slides; every page's rows cascade in on arrival.
- 2026-12-08 Price list page (owner only, demo-able): list (search across brand/type/model/notes in any word order, brand/type filters, sort, prices edited in place with Enter/Tab, E edits, Del deletes) and a glass tile grid (brands or types, then their products; a tile opens a price popover). Brands & types dialog for add/rename/remove. Two-way sync with the web portal: same fields and audit rows; brand/type lists read every sync, and a list changed on the web re-reads the price list (the web's renames leave no audit rows). Offline queue, conflicts and undo like the other portal pages.
- 2026-12-08 Dialog fields didn't take focus when the dialog opened (egui lays a new window out once invisibly and drops that pass); focus now waits for a visible frame.
- 2026-12-08 Narrow windows: page tabs get their own row in the top bar; Warranty log and Price list fold their filters onto a second row and show fewer columns.
- 2026-12-07 Follow-ups couldn't be edited: the row's click area sat on top of the inline editor and took its clicks (and focus). It now takes no clicks while editing.
- 2026-12-07 Table: Date/time column and header centered.
- 2026-12-07 Table: Shop column and header centered.
- 2026-12-07 Follow-up editor: Cancel/Save sat far below the text box (centered in a 400 px area). Now right under it.
- 2026-12-07 Warranty log: status filter read just "All" (now "Any status"); item, note and shop tooltips repeated the visible text (now only when it is cut off).
- 2026-12-07 Top bar title on two rows (business name above "Event Tracker"; one centered row when blank). Business name is in the new Settings dialog (gear icon).
