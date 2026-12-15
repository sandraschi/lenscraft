# Changelog - lenscraft

## Unreleased - Visit Board sync, WebGL2 3D viewer, pinch-zoom floorplans (2026-12-15)
- `lenscraft-mcp` (`server_visits.rs`): added `GET/POST /api/visits` and `PATCH/DELETE /api/visits/{id}` backed directly by `lenscraft_core::board::VisitBoard` (`visits.json`), so iPhone PWA, desktop `lenscraft-app`, CLI, and MCP tools share one atomic visit board.
- `lenscraft-mcp` (`server.rs`): `GET /api/worlds/{qid}/splat` now returns `X-World-Format` header (`ply`/`spz`); service worker cache bumped to `lenscraft-pwa-v3`.
- Mobile PWA (`mobile_ui.html`):
  - **Visits tab**: synced 4-column Visit Board (`Want to see` / `Seen` / `Favourites` / `Look up later`) with filter chips, column moves, inline notes, manual add form, delete, and offline queue + cache fallback when Goliath is unreachable.
  - **3D Walk-In viewer**: upgraded from CPU 2D canvas to GPU **WebGL2** soft-splat renderer (with 2D fallback), supporting ASCII `.ply`, binary little-endian `.ply` (RGB and 3DGS `f_dc_0/1/2`), and native gzip-decompressed Niantic `.spz` v1/v2/v3, plus 1-finger orbit, 2-finger pinch dolly, and double-tap reset.
  - **Floorplans**: added multi-touch pinch-to-zoom (`1x`-`5x`), drag-pan, double-tap zoom toggle, and `+`/`-`/`1x` controls.
- `lenscraft-core` (`vision.rs`): `OllamaHttp` now bypasses `HTTP_PROXY` for loopback Ollama URLs (`127.0.0.1`, `localhost`, `[::1]`).

## Unreleased - iPhone Safari PWA + Goliath backend (2026-12-08)
- `lenscraft-mcp`: upgraded service worker (`lenscraft-pwa-v2`) to network-first with cache fallback for `/` and navigation requests, cleaning old caches on activate so iOS Safari does not pin stale PWA HTML.
- `lenscraft-mcp`: added `POST /api/warm` (1-token `keep_alive: "15m"` ping to Ollama so `gemma4:12b` preloads into VRAM on PWA open) and `POST /api/explain` for progressive two-step identify-then-explain flow.
- `lenscraft-mcp`: `POST /api/identify` now accepts `museum_slug`, runs server-side pack matching against `packs/{slug}.json` (0 KB uploaded from iPhone), returns `pack_matches`, and skips blocking explanation when `length` is omitted.
- `lenscraft-mcp` / `lenscraft-core`: `GET /api/health` now reports `speech_ready` via `SpeechMcpHttp::health()`.
- Mobile PWA (`mobile_ui.html`): added fixed iOS bottom tab bar (Lens / Museums / 3D / Visits) with safe-area bottom inset, live Goliath health pill, equal-weight Shoot Artwork + Shoot Wall Label buttons, language (`en`/`de`/`ja`) and voice (`kokoro`/`windows`/`browser`) selectors, Safari `audio/mp4` (`question.m4a`) MediaRecorder support, iOS `<audio>` autoplay unlock via synchronous silent WAV on tap, and sentence N+1 WAV prefetching.
- Added `scripts/install-lens-service.ps1` to build and register `lenscraft-mcp serve --port 11265` persistently via NSSM (elevated) or per-user Scheduled Task (`LensCraftServer`) alongside `tailscale-serve.ps1`.

## Unreleased - local Overpass (2026-12-03)
- Venue search asks the local Overpass from giscraft's `deploy/overpass/compose.yaml` (127.0.0.1:11264, Austria) first when the search centre lies in its coverage (`LENSCRAFT_OVERPASS_LOCAL`, `LENSCRAFT_OVERPASS_LOCAL_BBOX`); not running means an instant refusal and the mirrors as before; an empty local answer is checked against a mirror.
- Mirror list: kumi.systems removed (gone), overpass.private.coffee added, overpass-api.de moved last (mostly 502 at capacity). Identifying User-Agent with the repo URL.

## Unreleased - fixes from a live click-through (2026-12-03)
- lenscraft-mcp: MCP `initialize` now negotiates the protocol version: the client's requested version is echoed when supported (2026-07-28, 2025-11-25, 2025-06-18, 2025-03-26, 2024-11-05), else 2026-07-28. Claude Desktop rejected the fixed 2026-07-28 reply with 'Server's protocol version is not supported' and did not load the server for Cowork/Code sessions.
- Visit Board: the selected card's note/remove row is drawn above the board; below it, the
  scrolling board pushed it out of the window. Sun/Moon button treats every light skin as light.
  Wizard step tabs use normal text (were faded grey on light skins; the root cause, faded
  `ui.weak` text, is fixed in craft-biz-ui).

## 0.4.0 (unreleased) - visit board, first-run setup, skins (2026-12-02)
- Visit board: a kanban of works (Want to see / Seen / Favourites / Look up later) on the
  shared craft-biz-ui board. `lenscraft-core::board` keeps it in `visits.json` in the app data
  folder (`LENSCRAFT_HOME` or `%LOCALAPPDATA%\lenscraft`); a damaged file is reported and never
  overwritten. Same functions behind the app (View > Visit Board, F9, "Add to Visit Board" on a
  result), the CLI (`lenscraft-mcp board list|add|move|remove`) and MCP (`lens_board_list`,
  `lens_board_add`, `lens_board_move`, `lens_board_remove`). Drag and drop, undo, notes,
  Wikidata links; a Wikidata id can only be on the board once.
- First-run setup: a five-step wizard (what it does and does not do, vision model with a real
  Ollama check, speech with a real speech-mcp check, language, home museum, look). Shown while
  `setup.json` is missing; "Skip for now" only hides it for the session; Help > First-run Setup
  opens it again. The home museum becomes the default place.
- Skins: the shared craft-biz-ui skin engine (9 palettes, card frames, backdrops, Daylight
  Studio light skin with at least 7:1 contrast) replaces the old dark/light toggle: View > Skin,
  the Sun/Moon button, and the skin card in Preferences. Saved per user.
- UI tests (egui_kittest) found two real bugs before release: the board would have panicked
  on its first card (the kanban font family was never installed), and text fields lacked
  accessible names. Both fixed.
- CI: GitHub workflow (Windows and Linux) with the craft-biz sibling checkout.
## 0.3.1 (unreleased) - audit of L2-L8 (2026-12-02)
Live-tested every step against Ollama, Wikidata, Overpass and speech-mcp; fixed what was wrong.
- Grounding: searched Wikidata for "title + creator" as one label string and took the first
  hit, so Bruegel's Tower of Babel was not found and "The Kiss" grounded to Max Ernst. Now it
  searches full text and labels, and accepts only an artwork whose title matches (labels and
  aliases in en/de/fr/it/es/nl) and whose creator's surname matches. `creator_confirmed` says
  whether the creator was checked.
- Grounding now feeds the verdict (`apply_grounding`): no Wikidata match drops `likely` to
  `uncertain` ("the title may be wrong"); a creator-confirmed match whose collection is the
  museum the visitor named lifts `likely` to `identified` with the new basis `grounding`.
  Wired into `explain`, the phone server and the app's Ground button.
- Floorplans: four room artwork ids were hallucinated (an asteroid, coccydynia, a North Korean
  university). Replaced with verified ids (Tower of Babel Q15293656, Hunters in the Snow
  Q500985, Cellini Salt Cellar Q697208); The Peasant Wedding fixed to Q603751 in
  `prep-iconic-worlds.ps1`. Rooms are labelled schematic (not to scale); unverified room
  numbers removed. All 18 museum ids checked and correct.
- Collection packs: the shipped packs have no image signatures, so "image matching" listed the
  pack order as matches. The matcher now refuses to match by image without signatures and
  falls back to hint words; the app labels the score as a rough hint. Pack builds get a 90 s
  timeout (the SPARQL query timed out at 12 s).
- Venues: overpass-api.de does not answer from Goliath; Overpass now tries mirrors, French first.
- Explanations: "sourced" needs two shared long words with one sourced fact, not one; a guide
  that runs past its token cap is a clear error. Transcriptions drop JSON debris and
  zero-width characters (gemma4:26b leaked `"}`). Offline errors no longer say "vision model".
- Measured: gemma4:26b named both test paintings correctly 5/5 (12b added "(Variation)" to The
  Kiss 3/3); both about 2.5 s warm; 26b needs 16 GB VRAM and 47 s to load. Default stays 12b.
## 0.3.0 (unreleased) - World Museums, Floorplans & 3D Walk-Ins (M1-M5)
- `lenscraft-core`:
  - `museums.rs`: World Museum Directory (`WORLD_MUSEUMS`, 18 flagship art museums across Vienna and global capitals) with search and Haversine distance sorting.
  - `floorplan.rs`: Multi-level floorplan engine (`parse_overpass_floorplan` for OSM `indoor=room`, `curated_floorplan` for KHM/Louvre, `point_in_polygon` room hit-testing).
  - `worlds.rs`: Persistent 3D Walk-In Simulation DB (`worlds/worlds_db.json`, `WorldKind::Painting` / `GalleryRoom`) + pure-Rust `generate_relief_ply` generator.
- `lenscraft-mcp`:
  - `GET /api/museums`, `GET /api/museums/{slug}/floorplan`, `GET /api/pack/{slug}` for all 18 museums, `GET /api/worlds`, `GET /api/worlds/{qid}/splat`, `POST /api/reground`.
  - Mobile PWA (`mobile_ui.html`): **Museums** directory + interactive SVG floorplan + **3D Walk-In** `<canvas>` viewer + **Fix Work** correction flow.
  - Prep scripts: `scripts/prep-world-museums.ps1`, `scripts/prep-iconic-worlds.ps1`.
- `lenscraft-app`:
  - `Museums` menu + interactive **World Museums & Floorplans** window with `egui` room polygon painter and 3D walk-in status.

## 0.2.0 (unreleased) - lens steps L2 to L8
- `lenscraft-core`:
  - L2: `IdentifyMode::Label` label-first prompt path, `venue` Overpass GPS narrowing
    (`nearby_venues`, Haversine distance), `grounding` Wikidata + Wikipedia lookup
    (`ground_work`, `ground_result`, `SourcedFact`), and `explain` long-form museum guide
    in `30s` / `3m` / `10m` lengths with verified `[sourced]` / `[visual]` / `[model]`
    attribution.
  - L3/L5: `speech` sentence-streamed TTS (`split_sentences`, `synthesize_sentences`) and
    STT (`transcribe_file`) via `speech-mcp` (`http://127.0.0.1:10909`), plus `qa`
    grounded follow-up Q&A (`answer_followup`).
  - L8: `collection` per-museum spatial color signature + text pack (`build_wikidata_pack`
    for KHM `Q95569`, `match_collection`, `save_pack`/`load_pack`).
- `lenscraft-mcp`:
  - CLI subcommands: `venues`, `ground`, `explain`, `speak`, `pack-build`, `serve`, plus
    `identify --mode auto|artwork|label`.
  - MCP tools: `lens_venues`, `lens_ground`, `lens_explain`, `lens_speak`, `lens_pack`.
  - L4/L5 HTTP `lens-server` on port `11265` with mobile web UI (camera, GPS, compass
    heading, `30s`/`3m`/`10m` guide, sentence-streamed TTS, push-to-talk mic, barge-in)
    and `scripts/tailscale-serve.ps1`.

## 0.1.0 (unreleased) - lens step L1
- `lenscraft-core`: photo preparation (EXIF rotation, downscale to 1536 px, JPEG; HEIC/AVIF
  refused with a clear message; decompression-bomb check before decode), Ollama vision
  transport with capability check, identify with a JSON-schema answer and a 1500-token
  output cap, one retry with a repetition penalty when the model loops, deterministic check
  of candidates against text read in the photo, verdict `identified` / `likely` /
  `uncertain` with its basis. No numeric confidence. `identified` requires text in the
  photo that names the title; recognition alone is at most `likely` (measured: about one
  confidently wrong title in five on a famous painting).
- `lenscraft-mcp`: CLI `identify` and `status`, MCP stdio server with `lens_identify` and
  `lens_status`; failures set `isError`, CLI exits 1.