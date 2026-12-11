# bonito — project init

**bonito** = a keyboard-driven terminal UI (Rust, ratatui) for [kuna](https://github.com/Noelo-Lab/kuna), the
agent-first Rust decompiler originally ported from Ghidra. v1 = every user-facing kuna feature, vim motions throughout,
REA as an optional second engine (scope + roadmap below; engine contracts in `agents/memory/kuna.md`).

Read first, then `agents/memory/`, the last 3 `agents/handoff/` files, the newest audit + review, and the board
(`scripts/task.sh`). Code carries **no rationale**: the *why* is only in `agents/memory/`.

## Status — 2026-12-11
- Bootstrap done: crate `bonito` 0.1.0, workflow rules (`CLAUDE.md`), CI (`ci.yml`) and release (`release.yml`)
  pipelines, public repo `atirelli3/bonito` with a `main` ruleset, type labels, Projects board **bonito**
  https://github.com/users/atirelli3/projects/1 (Todo / In Progress / In Review / Done).
- Renamed tuna → bonito (#3). v1 plan approved 2026-11-24; its items are on the board (below). Design recorded (#4).
- kuna driver done (#5, #32, #33): bonito finds, version-checks and drives the pinned kuna (`functions`, `decompile`,
  `disassemble` by address) with a cleared environment, a deadline, an output cap and cancellation.
- TUI shell done (#6): `bonito [--kuna PATH] <binary>` shows the function list, a code pane and a status area;
  `q` / `ZZ` / `:q` quit. Vim keymap done (#7): counts, prefixes, marks, `:` `/` `?` prompts with history.
- Core views done (#8, PR #55): worker, `Pane` cursor, decompile / disassembly views, follow call (Enter), `:e
  NAME|0xADDR`, jumplist (`Ctrl-o` / `Ctrl-i`, `src/jumps.rs`), marks, and `/ ? n N * #` search in both panes. This
  is the MVP (first release candidate); `v0.1.0` is not tagged.
- kuna hardening done (#42, PR #60): kuna runs in a private 0700 per-session directory (`src/kuna/scratch.rs`) and, on
  Unix, in its own session (`detach`, the repo's only `unsafe` block). CI pinned by SHA with Dependabot (#35, PR #61).
- Shutdown hardening done (#59: #63, #64, #65): a stopped kuna call SIGKILLs kuna's process group (Unix,
  `kill_group`); SIGTERM / SIGHUP end the loop cleanly (`signal-hook`, `app::spawn_signals`: terminal restored, kuna
  cancelled, scratch removed); on Windows kuna starts with `CREATE_NO_WINDOW`.
- Kuna options done (#10: #74–#76, branch `feat/10-kuna-options`): `:set` / `:set!` / `:set NAME&` / `:mode` / `:mode!` re-decompile
  with the options chosen (`namestyle ghidra` renames `v1` to `xVar1`), `:catalog` / `:modes` / `:docs [TOPIC]` browse kuna's
  own reference data (`agents/memory/kuna.md`, "Options, modes and docs").
- Data and navigation views done (#9: #69–#72, branch `feat/9-data-views`): `gr` callers (`xrefs --to`), `gh` hex, `gp` p-code,
  `gs` strings, `gi` summary, `:crypto`, `:blobs`. Views of the whole binary use address 0 and are titled by the file;
  an answer that may be incomplete says so in the status line (`agents/memory/kuna.md`, "Data and navigation views").
- Call graph done (#12: #79–#82, branch `feat/12-call-graph`): `gc` shows the function's callers upward and callees
  downward as a tree, each function expanded once (`(above)` after), Enter re-centres it; one `decompile-graph` load
  per session, `none direct` when a list is empty (`agents/memory/kuna.md`, "Call graph"). Driven on a pty on
  `hello.elf`: `gc` on `main`, Enter on `square`.
- Whole-binary cache done (#11: #84–#90, branch `perf/11-whole-binary-cache`): on open, `kuna decompile-project --stream`
  fills a per-user cache in the background (`exporting N/M functions` in the status line); the function list and the
  decompile of every finished function come from it (`from the whole-binary cache`, default options only); the next
  open of the same binary needs no `kuna functions` and no per-call decompile; `:export DIR` copies the project out
  (`agents/memory/kuna.md`, "Whole-binary export"; `decisions.md`, "Whole-binary cache"). Driven on a pty on `/bin/ls`:
  first open, second open, `:set! namestyle ghidra` (cache not used), `:export`.
- Unpack and FID done (#13: #93–#98, branch `feat/13-unpack-fid`): `:unpack [IMAGE]` unpacks (UPX, NEOLite, PKLITE, or one image
  of a dyld cache) into the cache on a thread of its own and re-opens the result in a new session of the same terminal
  (`src/session.rs`); `:unpack --list` lists a dyld cache's images (`View::Images`); `:fid DB` shows what a kuna `.fid`
  database says about the function shown or selected, as a guess (`View::Fid`) (`agents/memory/kuna.md`, "Unpack and FID";
  `decisions.md`, "Unpack and FID"). Driven on a pty: the UPX fixture before / after `:unpack` (0 → 70 functions), the cached
  re-open, a dyld image, a failing unpack, `:fid` on `fid_audit_x86_64`.
- REA engine done (#14: #103–#107, branch `feat/14-rea-engine`): `:rea CMD [ARGS..]` runs an exact-name allow-list
  (`analyze function decompile instructions search xrefs trace providers capabilities doctor`) through REA's kuna
  provider (`REA_KUNA_COMMAND`), on a thread of its own, into a new pane (`View::Rea`); refused on native Windows
  (`agents/memory/kuna.md`, "REA (#14)"; `decisions.md`, "REA engine"). `src/app.rs` was split first (`app/search.rs`)
  to stay under the 800-line ceiling. Not yet driven on a pty with the real `rea-agents` CLI.
- Visual mode and yank done (#15: #110–#114, PR #115, branch `feat/15-visual-mode-yank`): `v`/`V` start, switch, or
  end a char-wise or line-wise selection on the pane with the focus (code pane or function list, full vim fidelity
  in both); `y` copies it to the system clipboard via OSC 52 (`src/clipboard.rs`), wrapped for tmux/screen
  passthrough only (`decisions.md`, "Visual mode and yank"). `Esc`, or opening a different view, clears a selection
  left behind. Rendered as a reversed highlight in both panes; `ui.rs`'s tests moved to `src/ui/tests.rs` to stay
  under the 800-line ceiling. Landed as 2 commits (view+keymap+clipboard+app, then ui), not 5, for a gate reason
  recorded in `decisions.md`. Not yet driven on a pty against a real clipboard (plain terminal, then tmux, then
  screen).
- 6-target release done (#16: #117–#119, PR #120, branch `ci/16-6-target-release`): `release.yml` also triggers on a
  `pull_request` scoped to its own path (dry-runs all 6 `upload` builds, `ci`/`create` skip cleanly on a PR); added
  `aarch64-pc-windows-msvc` on `windows-11-arm` (verified building natively in CI); `create` publishes `kuna.sha256`
  (derived from `kuna-version`) as a release asset (`agents/memory/decisions.md`, CI/CD).
- Quick installers done (#17: #121–#123, PR #124, branch `feat/17-quick-installers`): `install.sh` / `install.ps1`
  at the repo root, self-contained (`curl | sh` / `irm | iex`), each with a `--selftest`/`-SelfTest` mode checked in
  CI (shellcheck, PSScriptAnalyzer). Fetch bonito via GitHub's `/releases/latest/download/` pattern, verify sha256,
  co-install the pinned kuna from `kuna.sha256` if missing/outdated (`agents/memory/decisions.md`, "Install
  channels"). Not yet driven end to end on a clean machine: no release tagged yet.
- LICENSE done (#1, PR #125): Apache-2.0 (user's choice, matches kuna); `Cargo.toml` has `license = "Apache-2.0"`.
  Unblocks #18, #19.
- `v0.1.0` tagged and released (2026-12-11): 6 target archives + sha256 + `kuna.sha256`, all live at
  https://github.com/atirelli3/bonito/releases/tag/v0.1.0.
- Installer fix done (#127: #128, #129, PR #134): `install.sh`/`install.ps1` were fetching the wrong checksum
  asset name (404 on every real install, found only once a real release existed) — fixed; `ci.yml` now runs both
  installers for real against the live latest release on every PR (`agents/memory/decisions.md`, "Install
  channels").
- Nix flake done (#19: #130, #131, PR #137): `flake.nix` exposes `packages.bonito`/`packages.kuna`, targeting
  `x86_64-linux`/`aarch64-linux`/`aarch64-darwin` (`x86_64-darwin` dropped — `nixpkgs-unstable` 26.11 no longer
  supports it); `ci.yml` gained a `nix` job (`agents/memory/decisions.md`, "#19").
- AUR packaging done (#18: #132, #133, PR #138): `pkg/aur/PKGBUILD` + a `release.yml` job `aur` that builds and
  dry-runs on every PR, pushing to AUR only on a real tag with `AUR_SSH_PRIVATE_KEY` set (`agents/memory/
  decisions.md`, "#18"). **Not yet actually published**: the user has no AUR account yet.
- Open: #66 (kill kuna's process tree on Windows: job object) — independent, optional.

## Layout
| Path | What |
|---|---|
| `src/` | the crate; `main.rs` stays thin (args, terminal, guard); `args.rs` the command line; `app.rs` state, the views cache, event loop, `RawWrite` (writes a `y`'s clipboard sequence to a real backend only); `app/search.rs` `/` `?` `n` `N` `*` `#`; `worker.rs` the kuna worker thread (functions, then the views asked for); `ui.rs` drawing (+ `ui/tests.rs`); `keymap.rs` the pure vim keymap; `view.rs` the pure text-pane cursor (motions, scroll, search, visual selection, `Selection`, `yank`); `jumps.rs` the pure jumplist; `clipboard.rs` the OSC 52 sequence (tmux/screen passthrough, hand-rolled base64); `kuna.rs` (+ `kuna/json.rs`, `scratch.rs`, `text.rs`, `tests.rs`) the kuna driver; `kuna/reference.rs` the catalog, modes and docs; `options.rs` the options a decompile runs with (`Options`, `Shared`); `worker/reference.rs` their views and the thread that loads them; `app/options.rs` the `:set` `:mode` `:catalog` `:docs` commands; `kuna/graph.rs` the call-graph types and `Kuna::graph`; `worker/graph.rs` the call-graph tree; `cache.rs` the per-user cache (key, entry, function list, publish, `:export`) and `cache/index.rs` serving a function from the export; `files.rs` `open_regular`; `kuna/export.rs` `Kuna::export` and the `.streaming` status; `worker/export.rs` the export thread; `app/events.rs` the input and signal threads; `app/lookup.rs` finding a function by name or address; `session.rs` the sessions (terminal once, one `Kuna` / `Cache` / `App` / threads per session, `drain`); `app/unpack.rs` `:unpack` (`Reopen`, the unpack job); `worker/unpack.rs` the images view and the unpack thread; `worker/fid.rs` the FID view; `kuna/unpack.rs` and `kuna/fid.rs` `Kuna::unpack` / `images` / `fid`; `cache/unpacked.rs` where an unpacked image is kept; `kuna/rea.rs` `Kuna::rea` / `locate_rea` and the allow-list; `app/rea.rs` `:rea` (the pending request, the job); `worker/rea.rs` the rea thread and its pane lines |
| `tests/` | `smoke.rs` drives the built binary through every path that ends before the terminal is taken over; `fixtures/` = `hello.elf` (+ `hello.c`), `data.elf` (+ `data.c`: a string, a crypto constant, a gzip blob) and recorded kuna JSON |
| `kuna-version` | the tested kuna version (line 1) + a sha256 per platform |
| `scripts/gate.sh` | push gate = CI `gate` job: fetches kuna, then fmt, clippy, tests + coverage ≥ 80% |
| `scripts/kuna.sh` | fetch the pinned kuna into `target/kuna/`, verified against `kuna-version` |
| `scripts/task.sh` | board: list open issues / set one issue's status (~6 GraphQL calls: pace it) |
| `.github/` | `workflows/ci.yml` (PRs + `main`), `workflows/release.yml` (`v*.*.*` tags), `dependabot.yml` (Actions, weekly) |
| `.claude/` | settings (`opusplan`), Haiku agents `search` / `tests` / `docs`, the `tests` hook |
| `.mcp.json` | the rust-anything MCP server |
| `agents/` | this file, `memory/` (the why), `handoff/`, `audits/`, `reviews/` |

## Toolchain
Rust stable (rustup, `~/.cargo/env` from `~/.zshenv`), cargo-llvm-cov (+ `llvm-tools-preview`), rust-anything 4.x,
gh with the `project` scope, jq.

## kuna, upstream (v1.1005)
- Cargo workspace in `decompiler/`: `kuna-cli` (the `kuna` binary), `kuna-decomp` (phases `p0_knowledge/`…`p9_emit/`),
  `kuna-analysis`, `kuna-sleigh` / `kuna-slacomp`, `kuna-console`, `kuna-wasm`, `kuna-ghidra`. Not on crates.io.
- CLI: `kuna decompile <bin> <fn>`, `kuna decompile <bin> <0xaddr> --addr`, `kuna decompile-project <bin>`
  (.c/.h/.asm), `--option <name> <value>` (`docs/options.md` upstream).
- Web UI (decompile.run): `integrations/web/` — `kuna-web.js`, `kuna-worker.js` over `kuna-wasm`.
- Releases: linux x86_64/arm64, macOS arm64/x86_64, windows x86_64; SLEIGH specs embedded in the binary.

## v1 roadmap (each is a parent issue; sub-issues are cut when its branch is)
Design: spawn `kuna` (`--json`) on worker threads → `mpsc` → ratatui loop; deps `ratatui`, `serde`, `serde_json` only.
Modules: `main.rs` (thin), `kuna.rs`, `rea.rs`, `app.rs`, `keymap.rs`, `ui.rs`; `kuna-version` pins the tested kuna.
| # | Item |
|---|---|
| #3 | rename → bonito (done) |
| #4 | record the v1 design (done) |
| #5 | kuna driver: pin + fetch script, locate, `functions`, `decompile`, `disassemble` (done) |
| #6 | TUI shell (done) · #7 vim keymap (done) · #8 core views (**MVP**, done) |
| #9 | xrefs, strings, crypto, blobs, hex, p-code, summary (done) · #10 options (done) (`catalog`, `:set`, `:mode`) |
| #11 | whole-binary cache (done) · #12 call graph (done) · #13 unpack + FID (done) |
| #14 | REA engine (static-only allow-list) (done) · #15 visual mode + OSC 52 yank (done) |
| #16 | 6-target release (done) · #17 `install.sh` / `install.ps1` (done, incl. a 2026-12-11 fix) |
| #18 | AUR `bonito-bin` (packaged, done; not yet actually published — no AUR account) · #19 Nix flake (done) |

## Open work / next steps
1. #66 (Windows process-tree kill) only when the user wants it: a job object needs `windows-sys` or hand-declared
   kernel32 calls (new `unsafe`).
2. #18 AUR needs an AUR account and the `AUR_SSH_PRIVATE_KEY` repo secret from the user before the package can
   actually be pushed; everything else (PKGBUILD, the release job) is done and dry-run-verified.
3. User, in the board UI: Workflows → "Pull request linked to issue" → status **In Review** (the API can't set it).
4. GitHub's `macos-latest` hosted-runner pool has an ongoing capacity outage (no ETA; confirmed via community
   reports, not a bug here) that cancels the `test (macos-latest)` required check. Merging past it needs a
   temporary ruleset bypass actor (added then immediately removed — never left in place); see
   `agents/handoff/2026-12-11-01.md` for the exact procedure. Revisit if/when GitHub's capacity recovers.
5. The cache could also serve disassembly (from the `.asm`) and absorb the graph cache; not done, not asked for.

6. By hand on a pty (only `TestBackend` and real-kuna tests so far; `gc`, `:set`, the cache and `:export` were driven on
   2026-11-25, `:unpack` and `:fid` on 2026-11-30): `gr gh gp gs gi`, `:catalog`, `:docs`.
7. Unpack follow-ups, only if wanted: sweep dead sessions' `.partial-*` and old `.unpacked` files, Enter on an image row,
   `--raw-lzma`, FID renaming (`kuna_fid_db`).
8. By hand on a pty with the real `rea-agents` 7.1.0 (Node, not bundled): `:rea providers`, `:rea doctor`, `:rea function
   main`, a refused command, PATH stripped, `:q` mid-run leaves no `rea`/`node` process behind.
9. By hand on a pty: `v`/`V` select, `y`, confirm the real OS clipboard updates — plain terminal, then under tmux
   (`set -g allow-passthrough on`), then GNU screen.
