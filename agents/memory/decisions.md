# Decisions — memory

Every user decision and kept/rejected proposal, with its reason. Read it before proposing a change of direction: an
item here is reopened only with a fact that did not exist when it was decided, and you say which.
Tags: `[USER-YES]` the user decided · `[KEPT]` user said keep · `[REJECTED]` proposed, stays out · `[WHY]` load-bearing
fact the code doesn't say.

## Repo and workflow
- [USER-YES] (2026-11-24) Public repo `atirelli3/tuna`: on GitHub Free only public repos get rulesets, which enforce
  PR + green CI on `main`.
- [USER-YES] (2026-11-24) Branch model `main` + tags: one branch per item off the starting branch, squash-merged by
  PR; a release is a `vX.Y.Z` tag on `main`. No `develop`.
- [USER-YES] (2026-11-24) Progress lives on the Projects board **tuna** (Todo / In Progress / In Review / Done) plus
  one label per type; items are parent issues, atomic tasks are their sub-issues (`gh issue create --parent`).
- [WHY] Closing keywords (`Closes #n`) fire only on merges into the default branch; anywhere else, close by hand.
- [WHY] No `paths-ignore` in `ci.yml`: a required check that never runs blocks the PR forever.
- [WHY] The board's Status options Todo / In Progress / Done keep their original IDs (In Review was added with
  `updateProjectV2Field` passing the old `id`s): the built-in workflows (item added → Todo, closed/merged → Done)
  point at those IDs.
- [WHY] Board workflows can't be configured through the API (only `deleteProjectV2Workflow` exists): change them in
  the board UI.
- [WHY] The `origin` remote is HTTPS, not SSH: on the user's Mac the global SSH key logs into GitHub as another
  account.
- [USER-YES] (2026-11-24) The project is renamed tuna → bonito (repo, crate, binary, board): `tuna` is Red Hat's IRQ
  tool in Arch `extra` and nixpkgs (`/usr/bin/tuna`), so AUR and Nix couldn't carry it; `bonito` is free on Arch, AUR,
  nixpkgs and crates.io. The two entries above keep the old name as history.
- [WHY] `scripts/task.sh` costs ~6 GraphQL calls and `gh issue create --parent` more: a burst of them trips GitHub's
  secondary rate limit ("API rate limit already exceeded") even while `gh api rate_limit` shows budget. Pace calls
  ≥10 s apart, never retry in a tight loop, and wait a few minutes once refused.
- [WHY] When GitHub's GraphQL is degraded (githubstatus.com, "Something went wrong while executing your query") `gh pr
  create`, `gh pr merge` and `scripts/task.sh` fail while REST works: open the PR with `gh api -X POST
  repos/<repo>/pulls`, merge with `-X PUT …/pulls/N/merge -f merge_method=squash`, delete the branch with `-X DELETE
  …/git/refs/heads/<branch>`; closing keywords still close the issues and the board catches up on its own.
- [WHY] Review agents are told read-only and to give kuna absolute `-o` paths: a relative one made a folder in the repo
  root. Check `git status` after a review round, and before `git add`.
- [WHY] The edit tools turn a `\u202e` escape in sent text into the raw character, which rustc refuses in a literal: in
  Rust source write `\u{202e}`; in a JSON string that a test parses, write it through a script with doubled backslashes.
- [WHY] This machine has no rustup (Arch system `rust` 1.98.1): `rustup component add llvm-tools-preview` is not an
  option. `cargo-llvm-cov` still works once installed (`cargo install cargo-llvm-cov`) because Arch's standalone
  `llvm`/`llvm-libs` package already ships `llvm-cov` / `llvm-profdata` at the same version as rustc's LLVM \u2014 check
  `rustc --version --verbose | grep LLVM` against `pacman -Q llvm`, install `llvm` if the versions would differ.
- [WHY] `gh`'s token needed two incremental scope refreshes this session (`gh auth refresh -s read:project`, then
  `-s project`) before `scripts/task.sh` could read, then write, the board. Ask the user to run it (`! gh auth refresh
  -s \u2026`) rather than retrying the same call.
- [WHY] The `rtk` hook does more than hide noisy lines (see the #13 entry below): on #15, `head -N file.rs > out`
  and `gh pr checks` each returned plausible-looking but fabricated content instead of the real bytes (an elided
  function-body skeleton for the former; a shrinking, nonstandard "Passed/Failed" summary for the latter, across
  three calls in a row). Caught only by cross-checking against the `Read` tool (accurate every time this session)
  and `rtk proxy <cmd>` (raw, unfiltered). Verify any Bash output through one of those two before acting on it for
  a mechanical refactor (extracting or moving file content) or a merge go/no-go decision \u2014 especially output that
  looks suspiciously condensed, or whose numbers move the wrong way between repeated calls of the same command.
- [WHY] `rea-agents` (REA) refuses to run on Node versions outside `^22.23.4 || ^24.22.1 || >=26.12.1`; this machine's
  mise default (25.9.0) is outside that range. `mise install node@26.15.0` then `mise exec node@26.15.0 -- rea \u2026` (or
  `npm i -g rea-agents@VERSION` run the same way) is needed to install and run it at all, including just to record
  fixtures.
- [WHY] (2026-12-10) `gh issue create` has no `--json` flag (it only prints the new issue's URL): parse the number
  from the URL (`${url##*/}`) rather than retrying with a flag that doesn't exist.
- [WHY] (2026-12-10) GateGuard's Fact-Forcing Gate re-triggers per file path on its *first* Edit/Write touch each
  session, even right after stating the same four facts for a sibling file in the same turn, and even when a prior
  Bash search already covered the claim (only Glob/Grep/LS/shell search count, not Read). Some paths (workflow
  files under `.github/`, `CLAUDE.md`) are additionally flagged "sensitive," where prior-search credit is disabled
  outright. Cheapest response: restate the four facts briefly and retry, rather than trying to dodge it.

## Product scope (v1)
- [USER-YES] (2026-11-24) Goal: a Rust TUI with every user-facing kuna feature, interactive, vim motions throughout
  (counts, `g`/`z`/`Ctrl-w` prefixes, `/` search, `:` commands, jumplist, marks). REA is an additional engine on by
  default: detected on PATH, never bundled. Engine contracts live in `kuna.md`.
- [USER-YES] (2026-11-24) bonito drives kuna by spawning its CLI (`kuna.md`, "kuna releases and pinning").
- [USER-YES] (2026-11-24) Release targets, 6: x86_64 + aarch64 for Linux, macOS and Windows; `aarch64-pc-windows-msvc`
  is built on `windows-11-arm` and drives kuna's x64 build under Windows' emulation.
- [USER-YES] (2026-11-24) Install channels: `install.sh` / `install.ps1`, AUR `bonito-bin`, a Nix flake.
- [WHY] Installers are hand-written, not cargo-dist: cargo-dist would replace our CI-gated `release.yml` and can't
  co-install the pinned kuna. AUR and Nix wait on the LICENSE (#1) and, for AUR, an account + `AUR_SSH_PRIVATE_KEY`.
- [WHY] (2026-12-10) `install.sh`/`install.ps1` are self-contained (no repo checkout, run via `curl | sh` /
  `irm | iex`), so they duplicate — not reuse — `scripts/kuna.sh`'s platform-detection and fetch-verify-extract
  pattern; what they pull from differs (bonito's own GitHub release vs a local `kuna-version`). They fetch
  `https://github.com/atirelli3/bonito/releases/latest/download/ASSET-NAME` directly (GitHub's documented stable
  URL for the latest release's named asset: no API call, no `jq`, no rate limit) rather than parsing the GitHub API,
  since the asset names (`bonito-$target.$ext`) carry no version. kuna's own download needs its *pinned* tag
  (`kuna.sha256`'s filenames embed the version), never `kuna`'s own `latest`. `--selftest`/`-SelfTest` runs the
  platform-detection and `kuna.sha256`-line-parsing against fixture strings with no network, wired into CI
  (`shellcheck`/`PSScriptAnalyzer`, both preinstalled on `ubuntu-latest`/`windows-latest`) as the one runnable check
  for that parsing logic, per the project's testing rule.
- [WHY] (#19, 2026-12-10) `flake.nix` reads `kuna-version` at eval time (`builtins.readFile` + a hand-split, since
  it's a plain text format, not TOML/JSON) rather than duplicating the version/sha256 pins: one source of truth for
  every install channel. `packages.kuna` (`fetchurl` the pinned tarball, `autoPatchelfHook` on Linux for
  `libgcc_s`/`libm`/`libc`) wraps `packages.bonito`'s `BONITO_KUNA` to itself by default (`wrapProgram
  --set-default`, still overridable) so `nix run`/`nix build .#bonito` gets a working kuna with no extra step.
  `packages.bonito` (`rustPlatform.buildRustPackage`, `cargoLock.lockFile = ./Cargo.lock`) sets `doCheck = false`:
  the real test suite needs a fetched kuna binary and `/bin/sh`, neither available inside the Nix build sandbox;
  `scripts/gate.sh` already runs the tests for real. Targets `x86_64-linux`/`aarch64-linux`/`aarch64-darwin` only —
  `x86_64-darwin` (Intel Mac) was dropped: `nixpkgs-unstable` 26.11 removed it entirely (no package set, no
  installers), independently confirmed by `cachix/install-nix-action` v32 doing the same. Verified in a Docker
  `nixos/nix` container (no local Nix on this machine): `nix flake check --all-systems` and `nix build .#bonito
  .#kuna` both pass, built `bonito --help` and `kuna --version` (= `kuna 1.1005`) both work.
- [WHY] (#18, 2026-12-10) `pkg/aur/PKGBUILD` (`bonito-bin`) `depends=('kuna' ...)`: a *virtual* dependency, resolved
  against AUR's own `kuna`/`kuna-git` or `kuna-bin` (which `provides=(kuna)`) — whichever the user has, possibly not
  the exact pinned version; bonito only ever warns on a version mismatch (`src/kuna.rs`'s `version_warning`), never
  refuses, so this is safe. No `.SRCINFO` is committed (generated output; the release job regenerates it fresh on
  every tag so it can't go stale). The release job's AUR push is hand-rolled, not a third-party action (user
  2026-12-10): the AUR deploy key never passes through someone else's code, pinned to AUR's published ed25519 host
  key (verified this session against `aur.archlinux.org`'s own fingerprint) rather than `ssh-keyscan`, which would
  trust-on-first-use with no verification. It runs, builds and shapes the package, and dry-runs on every PR
  touching `pkg/aur/**`; only the actual push is gated on a real tag *and* the `AUR_SSH_PRIVATE_KEY` secret being
  set, so the package can be prepared and proven before the user has an AUR account — a missing secret just logs a
  skipped notice, no red build. Security review caught the secret briefly living in job-level `env` (reachable from
  the unconditional build step, including on same-repo PRs — a real exfiltration path via a malicious PKGBUILD
  edit): fixed by moving it to the push step's own `env` and checking presence via a boolean step output instead.
  No README line yet: the package isn't actually published until the user creates the AUR account and secret.
- [WHY] (#127, 2026-12-10) The first real `v0.1.0` release exposed that both installers requested the wrong checksum
  asset name (`bonito-$target.tar.gz.sha256` / `bonito-$Target.zip.sha256`): `taiki-e/upload-rust-binary-action`
  actually publishes `bonito-$target.sha256` (no archive extension in the checksum's own name) — every real install
  was a 404 that `--selftest`/`-SelfTest` can't catch since it never touches the network. Fixed; `ci.yml`'s gate job
  and Windows leg now also run each installer for real against the live latest release and execute the installed
  `bonito --help` / `kuna --version`, so this class of bug fails CI next time. README's one-liner pipes into `bash`,
  not `sh`: the script uses bash-only syntax (`[[`, `BASH_REMATCH`) that a dash `/bin/sh` (Debian/Ubuntu) rejects.
- [WHY] ratatui `try_init` / `try_restore`, not `init` / `restore`: the latter panic, and the project rule is no panics.
- [WHY] No clap and no async runtime: one positional + `--kuna PATH`, std threads + `mpsc` for the kuna / REA jobs.
- [WHY] The crate-wide `#![allow(dead_code)]` of `src/kuna.rs` went with #49 (the worker calls `decompile` and
  `disassemble`); `src/kuna/json.rs` keeps one for the JSON fields no view reads yet, `src/view.rs` for `find` and
  `word`, `src/keymap.rs` for its unused actions: each `// ponytail:` marker names the issue that removes it.
  `#[expect]` would fail the test build (the lint doesn't fire there), and under `-D warnings` an unused `pub use`
  is an error: re-export a type only when something names it.
- [WHY] Unit tests that need a child process run `/bin/sh -c '…'` (Unix only), never a script file they just wrote:
  write-then-exec races with other test threads' fork (ETXTBSY).

- [WHY] `main` checks stdin and stdout are terminals before it spawns anything: crossterm falls back to `/dev/tty`
  when stdin is not a terminal, so a script or a test with piped stdio would start the UI on the user's own terminal.
  The smoke tests rely on it: each ends before `try_init`.
- [WHY] `open` holds a `Stop` guard (`kuna.cancel()` + join the worker) so kuna is stopped on every exit, a
  main-thread panic included. After `try_init`, `main` wraps ratatui's panic hook to act on the main thread only: the
  hook restores the terminal, and a worker's panic (caught and shown as an error in the status line) must not do that
  while the loop is still drawing.
- [USER-YES] (2026-11-24) SIGTERM / SIGHUP end the loop through a `signal-hook` thread (`spawn_signals`, #64), not a
  hand-declared `sigaction`: the crate is already in the tree through crossterm, so no new code is compiled and bonito
  gets no new `unsafe`. Keep it on the `0.3` line crossterm uses (a `0.4` compiles a second copy). The loop returns
  "stopped by SIGTERM", the terminal is restored, `Stop` cancels kuna (its process group dies, #63) and the scratch
  directory goes. Started only right before the loop reads it, so during startup (`kuna --version`, up to 300 s) a
  signal keeps its fatal default. Every signal is forwarded and a repeat does not kill: a terminal often sends SIGHUP
  then SIGTERM, and a kill mid-cleanup would leave kuna and the scratch directory behind; only SIGKILL cuts a hung
  cleanup short. A signal queued behind a quit key can still exit 0. Windows: no signals; kuna's process tree is #66.
  `require_file` is a UX pre-check, not a guard: the path is
  opened later by kuna and a symlink can be swapped in between; kuna only ever reads it.

## Keymap (`src/keymap.rs`)
- [USER-YES] (2026-11-24) The v1 bindings (approved with the #7 plan): motions `j k h l w b e 0 ^ $ gg G { } %`
  (arrows, Home/End, PageUp/PageDown too), `Ctrl-d/u/f/b`, `zt zz zb`, `Ctrl-w h l w W`, `Enter` follows,
  `Ctrl-o` / `Ctrl-i` (Tab) walk the jumplist, marks `m{x}` `'{x}` `` `{x} ``, `/ ? n N * #`, `:`, `gd ga gr gs gc gh gp
  gi` open the views, `q ZZ ZQ` quit. Crypto, blobs, unpack and the option views are `:` commands. `H M L`, folds, `.`
  and macros are out of v1.
- [WHY] `q` quits because there are no macros. `Ctrl-C` cancels a count, a prefix or a prompt, and quits only when
  there is nothing to cancel. `Esc` only cancels.
- [WHY] `count: None` and `Some(1)` differ (`G` is the last line, `1G` line 1); the cap is 99 999; `0` is `LineStart`
  unless a count is being typed. Counts are passed as typed: each view decides what they mean.
- [WHY] The keymap never interprets a `:` line: it emits `Command(String)` and `App::command` owns the commands.
  `App::apply` names every `Action` (no `_` arm), so an action a view forgets fails to compile.
- [WHY] Prompt lines are capped at 500 characters, each history (`:`, and one shared by `/` and `?`) at 100 lines
  with consecutive duplicates dropped; characters kuna's `is_unsafe` rejects are not typed, so the text always
  matches what is shown. Backspace removes one scalar, not one grapheme (no new dependency for it).
- [WHY] Windows reports AltGr (needed for `{` on many layouts) as Ctrl+Alt: `typed` treats that as a plain character
  and ignores every other Alt / Super key. Only `Ctrl-w` takes a Ctrl key as its second key.
- [WHY] `App.status` is kuna's (notes, errors); `App.message` answers the last key or command and the next key
  clears it. Never write command feedback to `status`: it can hold the only reason a request failed.
- [WHY] `keymap::View` is the view enum #8 imports, not a second one. The prompt draws on the last row of the screen,
  not of the status area, so it shows on a terminal of one or two rows.

## Core views (#8: `src/app.rs`, `src/worker.rs`, `src/jumps.rs`, `src/view.rs`, `src/ui.rs`)
- [USER-YES] (2026-11-24) `:e NAME|0xADDR` jumps to a function (name, alias or address) in the decompile view; one
  binary per session, `:e` never opens another file.
- [USER-YES] (2026-11-24) `/ ? n N * #` are vim search (jump to the next match) in both panes; there is no list filter.
- [WHY] One worker thread lists the functions, then answers `Request{view,address}` one at a time, and of the requests
  waiting only the newest **per view** (two panes asking at once both get an answer). It ends on `Kuna::cancel` (it
  polls every 100 ms) or when every sender is gone, so `App` may hold a `Sender` and drop in any order. A request the
  worker dropped is never answered: `open` asks again for a view that is `Loading` or `Failed`.
- [WHY] Status follows the view shown. `App.status` is only kuna's notes or failure for the function list; a view's
  notes or failure live in its `Loaded` entry and `App::view_note()` shows the current one's, so another view's "cut
  short" never lingers. A loaded view is never replaced by a later answer (an `Err` neither): the user's cursor stays.
- [WHY] Caps against a hostile binary: a view keeps 100 000 lines of 4 096 characters (cut, and a note says so), a
  worker panic keeps its message, at most 64 loaded views stay (arbitrary victims, never the one shown; #11 replaces
  it). A decompile with `code: null` is an error, not a blank pane.
- [WHY] `view::Pane` follows vim for `w b e { } % gg G` and the sticky column (a `h` / `l` that cannot move keeps it);
  checked against vim 9.1 on 30 000 random sequences with count 1. Known differences, all `// ponytail:` in the code:
  `$ ^ Ctrl-d/u/f/b %` ignore their count, a count past the last paragraph runs to the edge, brackets in strings
  count for `%`, case folds for ASCII only, one key can take ~1 s on text at the cap, sideways scroll is stateless.
- [WHY] `App::set_rows` is called only by `run` (from `ui::text_rows`); a test that draws or pages must call it, or
  the window is 0 rows and every `j` scrolls it. Focus moves to the code pane on every open, and the code pane takes
  the focus only with a view shown.
- [USER-YES] (2026-11-24) The jumplist (`src/jumps.rs`) is a stack like vim's `jumpoptions=stack`, 100 spots: a jump
  after `Ctrl-o` forgets the spots ahead. Every open (Enter, `gd` `ga`, follow, `:e`), `G gg % { }` in the code when
  the line changes, and a mark jump leave the view shown in it. `Ctrl-o` / `Ctrl-i` with nowhere to go are silent.
- [USER-YES] (2026-11-24) Marks: lower case belong to the view they were set in, upper case to the session (jumping
  to one opens its view); `'x` goes to the line's first non-blank, `` `x `` to the exact column. Code pane only, and
  only once its lines are there. No `''` mark.
- [WHY] Enter in the code follows a function's name, alias or entry address, never an address merely inside a
  function: a hex constant in the C would open whatever contains it. `:e` also takes any address inside a function. An
  entry beats a containing function; otherwise the first match in address order wins (duplicate names are not told
  apart). Follow keeps the view shown, `:e` opens the decompile view.
- [WHY] A recorded spot or mark in a view dropped from the cache (`evict`) comes back with the cursor at the top.
- [WHY] Search acts on the focused pane (`Pane::find`). `/` `?` use smartcase (no capital = ASCII case folded);
  `* #` take the word under the cursor, whole word and case-sensitive. `n` repeats in the stored direction, `N`
  reverses it and never changes it; the last search is stored even when it found nothing, and both panes share it.
  `* #` first move the cursor to the start of the word (`Pane::go_to_word`, as vim does), or `#` mid-word would find
  its own word; a word of punctuation only is skipped. Counts are ignored. A wrap says so ("search hit BOTTOM,
  continuing at TOP"); a miss says "not found: X"; code still loading says "nothing to search yet". Every search
  in the code (`/ ? n N * #`) leaves its line in the jumplist when the line changed, like `G gg % { }`. No list
  filter, no `hlsearch`; an empty `/` line does nothing (vim repeats the last search).

## rust-anything
- [WHY] rust-anything is a CLI + MCP server + skill, not a library: the dependency is the required tool
  (`cargo install rust-anything --locked`) plus `.mcp.json`, never a `Cargo.toml` entry.

## CI/CD
- [WHY] Coverage counts the binary that `tests/smoke.rs` runs (cargo-llvm-cov instruments `CARGO_BIN_EXE_*`): keep a
  test that runs the binary, or `main.rs` drags line coverage under 80%.
- [WHY] `release.yml` calls `ci.yml` (`workflow_call`) first: a tag never ships a build that CI hasn't passed.
- [WHY] `gh pr checks --watch` stops on a transient GraphQL error and reports nothing useful. Wait on
  `gh api repos/<repo>/commits/<sha>/check-runs` instead: all 3 checks (`gate`, `test (macos-latest)`,
  `test (windows-latest)`) present and no `conclusion` null (they appear a few seconds after the push).
- [WHY] Every CI job fetches the pinned kuna first (`gate.sh` on Linux, a `bash scripts/kuna.sh` step on macOS and
  Windows): the unit tests drive the real kuna on `tests/fixtures/hello.elf` and fail, never skip, when it is missing.
- [WHY] A macOS job can wait for a runner for ~15 minutes and end `cancelled` with no steps run: that is the runner,
  not the change. `gh run rerun <run-id> --failed` runs only that job; never merge before all 3 checks pass.
- [WHY] Every third-party action is pinned by full commit SHA with its version in a comment (a tag can be moved), and
  every checkout has `persist-credentials: false`. `dtolnay/rust-toolchain` takes the toolchain from its *ref name*,
  so a SHA pin needs an explicit `toolchain: stable` or it installs nothing useful. Dependabot (Actions, weekly,
  `ci:` prefix) bumps the SHA and the comment together; its PRs have no issue, the one exception to the workflow, and
  still need all 3 checks. A workflow edit is checked with `actionlint` (`pacman -S actionlint` here; `brew install
  actionlint` on macOS) plus the PR's own run.
- [USER-YES] (2026-12-10) Release targets, 6: `release.yml` also triggers on a `pull_request` scoped to its own path,
  dry-running all 6 `upload` builds (`taiki-e/upload-rust-binary-action`'s `dry-run: true`) so an edit is proven
  before the first real tag exercises it. `ci` runs only on `push` (a PR already runs `ci.yml` via its own trigger;
  calling it again would share that run's `ci-${{ github.ref }}` concurrency group and cancel it), which skips
  `create` by default (`needs: ci` + default `if: success()`); `upload`'s own `if` keeps it running on a PR despite
  `create` being skipped. `create` derives `kuna.sha256` from `kuna-version` (one `SHA  kuna-vVERSION-PLATFORM.EXT`
  line per pinned platform, same `.zip`-for-windows rule as `scripts/kuna.sh`) and uploads it as a release asset, so
  the installers (#17) can fetch and verify the pinned kuna without cloning the repo.
- [WHY] The UI needs a terminal and `main` refuses a non-terminal, so no test can start it (crossterm would fall back
  to `/dev/tty`). `tests/smoke.rs` covers every path that ends before `try_init`; the screen itself is covered by
  `TestBackend` tests, and a change to the live path is also run by hand on a pty (strip CSI before matching: ratatui
  redraws only the cells that changed, so a string can arrive in pieces).

## Data and navigation views (#9: `gr gh gp gs gi`, `:crypto`, `:blobs`)
- [USER-YES] (2026-11-25) The xrefs view (`gr`) shows the callers only (`xrefs --to`): one kuna call (each reloads the
  image); callees are in decompile and disassembly, where Enter follows them.
- [WHY] Strings, crypto, blobs and summary are views of the whole binary: requested at `address: 0`, titled by the file
  name (cleaned), cached like any view. `app::per_function` is an exhaustive `match`, so a new view must say which it
  is. `gd ga gr gh gp` from such a view take the list's selected function (the title says which); Enter on a function
  name in it opens that function's decompile view. `gs` and `gi` are keys, `crypto` and `blobs` are `:` commands.
- [WHY] An answer that may be incomplete never says "no references": an undecoded target, unwalked code and a short
  pointer list make `xrefs_reply` say "no references found … (see the status line)". A missing caller is worse than none.
- [WHY] Notes are capped once, in `join_notes` (`MAX_NOTES` = 10, then "more than 10 notes"): `coverage.notes`,
  `warnings` and `unwalked` come from the binary and every frame copies the status line. The summary pane shows at
  most `MAX_NOTES` warnings so the overview is never pushed off. A note kuna also printed on stderr is said once.
- [WHY] Text from the binary is cleaned twice for hex: `Text` while parsing, then the hex digits and the text column
  are forced to `[0-9a-f]` and printable ASCII (`dotted`), or a wide character misaligns the column.
- [KEPT] Review findings left as they are: peak memory of a hostile 64 MiB answer is a few times its size before
  `bounded` (same shape as decompile and disassembly); the `←` in a strings row can be forged by a string ending in
  `  ← main`; `Text` cuts at 1024 characters without a marker; `Kuna::hexdump` / `pcode` check no `target.address` (they
  pass `--addr`, so a symbol cannot redirect them); the xrefs `count`, strings `xrefs` flag and the summary `runtime`
  / `limits` are not read; `rows_reply` is not shared with `hex_reply` / `xrefs_reply`; `gd` from a binary-wide view
  does not take the word under the cursor.

## Kuna options (#10: `:set` `:set!` `:mode` `:mode!` `:catalog` `:modes` `:docs`)
- [USER-YES] (2026-11-25) `:set NAME VALUE` is checked against the catalog (unknown name, value not in `values`: refused
  with the allowed values; a `<…>` placeholder value accepts any); `:set! NAME VALUE` sends it anyway, so upstream option
  names that are not catalog rows can be set. `:docs` lists kuna's topics and `:docs TOPIC` opens one.
- [WHY] The active options apply to `decompile` only; the status line says `decompile options: …` while any is set.
  `:set` lists, `:set NAME` shows (or the catalog default), `:set NAME&` resets, `:mode [NAME]` shows or sets, `:mode!`
  skips the list of modes, `:mode auto` clears. `mode` is not an option name (`:mode` sets it).
- [WHY] What is typed goes to kuna's argv, so the characters are checked first, `:set!` included (`src/options.rs`): name
  and mode `[A-Za-z0-9_]+`, value `[A-Za-z0-9_.:/+-]+`, not starting with `-`, no `//` start or `://`, at most 100
  characters, at most 64 options. `Options` is an immutable value with private fields: the only ways to build one validate.
- [WHY] The app owns the options (`Shared`: options + generation under one lock) and gives the worker its handle, so they
  cannot differ. The worker reads `(options, generation)` before each request and tags the answer; the app drops a
  decompile answer of another generation (other views' answers stand). A change drops every cached decompile view and asks
  again for the one shown, without moving the focus; setting what is already set does nothing.
- [WHY] kuna's own failures are shown, not hidden: a failed reference load reaches the status line
  (`Knowledge::Failed`), each call of it is named in the error, and `:set` before it loads says so and points at `:set!`.
- [KEPT] Left as they are: a decompile reloaded by `:set` comes back with the cursor at the top and the jumplist / marks
  point at the old output (same rule as an evicted view); after a bad `:set!` value every decompile fails with kuna's
  message until `:set NAME&`; the reference thread and the worker can run kuna at the same time in one scratch directory
  (these commands read no files); `Reference` is as large as kuna's answer (cap 64 MiB), a hostile 64 MiB doc peaks at a
  few times its size before `bounded`; `:docs TOPIC` sends the topic's number and the worker lists the topics again to find
  its name (they differ only if kuna is replaced mid-session); the `named(...)` call sites of `Kuna::reference` have no test
  that fails one command (the wrapper is tested); `:set NAME` echoes the checked name only.

## Call graph (#12: `gc`)
- [USER-YES] (2026-11-25) The view is the full tree, like cflow: the function, then its callers upward and its callees
  downward, every level. A function is expanded once per direction and shown again as `(above)`; callees in call order,
  callers by address. Enter on a row re-centres the view on that function (a view per function, cached like the rest).
- [WHY] An empty list says `none direct` and the status line says calls through pointers are not edges: the graph holds
  static references only, and a missing caller is worse than none (as `xrefs_reply`). Rows tag a jump or data edge,
  `entry`, a thunk or import, and `indirect calls`.
- [WHY] A hostile graph is bounded three ways, all tested: the walk keeps its own stack (a 100 000-deep chain overflows a
  recursive one, and an overflow aborts, `guarded` cannot catch it); indentation stops at 40 levels (one step per level
  costs gigabytes) and the status line says so; rows stop at 16 MiB, because an `(above)` row repeats a node's whole
  name and ~8 MB of duplicate edges would become ~800 MB of lines before `bounded` cut them. One row past `MAX_LINES`
  is built so `bounded` reports the cut.
- [WHY] Enter in the graph follows the `0x…` on the row, not the word under the cursor: a name with punctuation
  (`puts@plt`) is cut at the `@`, and a thunk and its import share a name. A row without an address says "no function
  on this line". The loading text says "loading the call graph of X…": the one load can be slow on a large binary.
- [REJECTED] (2026-11-25) Showing the per-node `error` of the one decompile kuna runs on the way: edges are identical
  with or without it (hello 4 / 4, `/bin/ls` 306 each way), and a 1-second budget that runs out is expected. Also not
  read: `forwardsTo`, the header counts.
- [KEPT] Left as they are: the load runs on the one worker, so a slow graph holds every other view for that long (same as
  any kuna call; Failed is retried on `gc`); the load's stderr notes are lost when the first request names an address
  the graph lacks; Enter on an import or thunk that `kuna functions` does not list says "no function: 0x…"; `tree`
  rebuilds its index per request, O(E log E); the address on a row can be forged by a name holding `0x…` (Enter then
  opens another listed function); a binary rebuilt on disk is not re-read.

## Whole-binary cache (#11)
- [USER-YES] (2026-11-25) The export starts on its own when a binary is opened and the cache has none; progress is in the
  status line (`exporting 120/3153 functions`). While any `:set` / `:mode` option is set the cache is not used (it holds
  the default-option text only) and the status line says `(cache not used)`; resetting the options brings it back.
- [WHY] Layout: `<user cache dir>/bonito/` (`$XDG_CACHE_HOME`, else `~/Library/Caches` on macOS, `~/.cache`, or
  `%LOCALAPPDATA%`; only absolute paths count), made 0700 and refused when it is a link or has group/other bits. An
  entry is `<clean file name>-<FNV-1a hash of the key>`; the key (path, size, mtime, kuna version) is also stored in
  `key.json` and compared on every use, so a hash collision or a planted folder is a miss, never a wrong answer. FNV is
  written by hand: `DefaultHasher` is not stable across Rust versions.
- [WHY] Publishing: each session exports into its own `<entry>.partial-<pid>` and renames it to the entry when kuna is done,
  after writing `key.json` last (any `key.json` kuna left, a FIFO or a link included, is removed first and the new one
  made with `create_new`, 0600, or quit would hang on it). The rename comes first, so a finished entry of another
  session is never touched; only an entry that is not a finished export is removed, links as links and never their
  target. A leftover folder with this pid is cleared before an export starts.
- [WHY] An export is not published when kuna said anything (see `kuna.md`), when no function decompiled (none, or all
  failed), or when the binary changed meanwhile (the key is taken again). The thread always clears its folder and ends
  with one status message; a cleanup that fails is said too; the failure text is cut to 120 characters so it cannot
  push the version warning off the status line.
- [WHY] The function list is cached in `<entry>.functions.json` (format version, the key, the list), written to a new file
  and renamed, 0600; read back only as a regular file within 64 MiB, at most 1 000 000 functions of at most 64 aliases,
  never empty, with the names cleaned again. It is stored only when kuna said nothing; a store that fails is a note.
- [WHY] Everything read back is hostile: `open_regular` (`src/files.rs`) opens only regular files, with `O_NONBLOCK` (hand
  declared per OS: `0x800` Linux, `0x4` macOS and the BSDs) and a second check on the open handle, because a FIFO swapped
  in would block the worker and quit joins it. A block is served from `Served` (`src/cache/index.rs`) only when it is in
  bounds, at most 2 MiB, and its header names the address asked for, so a stale offset is a miss and never another
  function's text; `Served` starts over when the folder changes or the index gets shorter; exactly one `.c` file; an
  index line over 1 MiB stops the reading; lines that are not understood are counted and said as a note on the per-call
  answer. A function kuna failed in the export is decompiled per call.
- [WHY] `:export DIR` copies the finished export (but for `key.json`) into a **new** folder, through `open_regular` and
  `create_new` (owner-only on Unix, no overwrite, no links followed); it removes the folder it made if a copy fails.
- [KEPT] Left as they are: no eviction and no size cap (a folder per binary stays until it is deleted by hand, and a
  killed session leaves its `.partial-<pid>`); a kuna build with the same version string, or a same-size same-mtime
  replacement, is not told apart; any stderr note from kuna means no cache, so such a binary is exported again every
  session (the status line says why); progress that cannot be read shows plain `exporting…`; the first open runs the
  export, `kuna functions` and the per-call fallbacks together (RAM on a big binary); only the decompile view and the
  function list come from the cache (disassembly, xrefs, hex, p-code and strings stay per call); `:export` blocks the
  loop while it copies and expects a flat folder; `Progress.failed` is parsed and not shown; a FIFO swapped in between
  the check and the open is covered by `O_NONBLOCK` only on Linux, macOS and the BSDs; the Windows rename and the
  `-o` path are exercised by CI only.

## Unpack and FID (#13: `:unpack [IMAGE|--list]`, `:fid [DB]`)
- [USER-YES] (2026-11-30) The unpacked file goes into bonito's private cache folder (`<entry>.unpacked`, or
  `<entry>.<image>-<hash>.unpacked` for one image of a dyld cache), never next to the sample: a sample folder could ship a
  link with kuna's default name and kuna would write through it. FID is a query only (`:fid DB`): renaming through
  `kuna_fid_db` / `:set fid on` stays out.
- [WHY] Re-opening is a new **session** in the same terminal (`src/session.rs`). The terminal, the input thread and the signal
  thread are started once; each session has its own `Kuna`, `Cache`, `App`, worker / reference / export threads and a `Stop`
  guard, and returns the `Reopen` (path + note) when `:unpack` made an image. Between sessions `Stop` has joined every thread,
  the next kuna is located (`kuna --version`), then `drain` drops the old session's queued answers and stale keys; a queued
  SIGTERM / SIGHUP and a failed terminal read (that thread has ended) still end bonito. The note ("unpacked X (upx, N bytes)")
  is the new session's warning, shown all session.
- [WHY] The unpack runs on a thread of its own (`worker::unpack::spawn`, answer `Msg::Unpacked`), not on the loop: the first
  version blocked the loop up to the 300 s call deadline, so a SIGTERM / SIGHUP, `:q` and `Stop`'s `cancel` all waited. Now
  `Stop` cancels kuna and joins the job (`App::take_unpack_job`); `App`'s `Drop` joins one nobody took (a panic). One at a
  time: a second `:unpack` says "an unpack is running already". The screen shows `unpacking…` from the command until the
  answer.
- [WHY] A finished unpack is served again without running kuna: its name carries the entry's key hash (path, size, mtime,
  kuna version), kuna writes `<it>.partial-<pid>` (cleared first, links removed as links) and `publish_unpacked` renames it
  into place, refusing when the binary changed meanwhile (`Cache::unchanged`); a cache hit is refused for the same reason.
  `:unpack` on an unpacked image says it is not packed (kuna's reason) and the session goes on.
- [WHY] `:fid`'s database lives in `Options` (the worker already reads `(options, generation)` per request), but it is not a
  decompile option: `is_default()`, `args()` and `Display` ignore it, so the cache stays in use and the status line shows no
  option. There is one generation: `:set` / `:mode` also drop the cached FID lookups and re-ask the one shown (cheap);
  `:fid DB` drops them even for the same database (the file may have changed) and asks once. The path is made absolute with
  `std::path::absolute`, not `canonicalize`: on Windows that returns `\\?\C:\..`, which the network-location check refuses.
- [KEPT] Left as they are: partials of a dead session and finished `.unpacked` files of stale keys are never swept (same as
  the export's `.partial-<pid>`; an unpacked dyld image can be large); two sessions on Windows publishing the same unpack can
  fail the rename; the database file can be swapped for a FIFO or a huge file between `check_database` and kuna's open (kuna
  takes a path, not a handle); `kuna --version` for the next session runs with the old frame on screen and the signal thread
  installed, so a hung probe ends on a queued signal only after its 300 s deadline; the terminal is restored after the old
  session's threads are joined (short: they end on `cancel`); PKLITE's `unpacked_size` is unchecked (no fixture), a mismatch
  is an error naming both numbers; Enter on an image row does nothing (`:unpack NAME`); `--raw-lzma` is not exposed;
  `src/app.rs` is over the 800-line soft ceiling.
- [WHY] Workflow lessons of this item: the shell's `cd` can stick between calls (use absolute paths); zsh does not split an
  unquoted `$var` into words; the safety check refuses an `rm` whose target is a shell variable (write to fresh names
  instead); the `rtk` filter hides `ls` and some `cargo test` summary lines (use `tail`); GateGuard asks its facts once per
  new file.

## REA engine (#14: `:rea CMD [ARGS..]`)
- [USER-YES] (2026-12-10) The REA command allow-list is an **exact-name list** (`src/kuna/rea.rs`'s `NATIVE` + `GLOBAL`),
  not the `inspect-*` / `compare*` wildcards the original product-scope research proposed: REA's catalog has grown live
  commands (`inspect-adb-device`, `inspect-web-page`, `inspect-electron-page`, …) under those same prefixes since then.
  Full contract (allow-list, stdout-on-exit-1, version probe, worker-bypass, sanitization) in `kuna.md`, "REA (#14)".
- [USER-YES] (2026-12-10) On native Windows, `:rea` is refused ("rea needs Linux or macOS (or WSL2)"); WSL2 is unaffected.
- [WHY] Workflow lesson of this item: four independent reviewer passes (rust, security, silent-failure, code) each caught
  a real bug the others missed across the three commits — a `reworded` catch-all still saying "kuna" for `Cancelled` /
  `Scratch` / `Control` / `Read`, unsanitized REA error fields bypassing `kuna::text`, a spawn-failure leaving a pane stuck
  in `Loading` forever (uncovered by `evict()`), and `App::open`'s generic re-ask fallback corrupting a still-loading
  `:rea` pane on a jumplist revisit. Running all four dimensions in parallel on a new driver/command surface, not just
  rust + code review, is worth the cost.

## Visual mode and yank (#15: v/V, y)
- [USER-YES] (2026-12-10) Scope: char-wise (`v`) and line-wise (`V`) selection, in both the code pane and the function
  list — full vim fidelity in the list too (not a linewise-only simplification), since the user asked for literal vim
  semantics everywhere. `y` copies the selection to the system clipboard via OSC 52. No paste, no block-visual: bonito
  only views kuna's output, so there is nothing to write back and no use case for a block selection.
- [WHY] zellij and tuios answer or forward a bare OSC 52 themselves; wrapping it the way tmux and GNU screen need
  (DCS passthrough) would break it for them, since neither understands that frame. `src/clipboard.rs` detects only
  `$TMUX` / `$STY`; everything else (zellij, tuios, kitty, wezterm, a plain terminal) gets the bare sequence.
- [WHY] Landed as two commits, not five (one per sub-issue, #110-#114, as usual): `cargo clippy --all-targets -D
  warnings` is a whole-program dead-code check, and `App::apply`'s exhaustive match on `Action` (no `_` arm,
  deliberately, see the keymap.rs entry above) means `view.rs`'s `Pane` API, `keymap.rs`'s new actions,
  `clipboard.rs` and `app.rs`'s wiring cannot each pass the gate standalone — confirmed by three separate reviewer
  passes on an interim diff, after the first naive five-commit split hit exactly this wall. They landed together;
  the UI highlighting (`ui.rs`) stayed a separate commit since it is purely additive (nothing it adds becomes dead
  if the rest is already wired, and rendering is a visibly separable concern from selection-tracking).
- [WHY] Esc clears a visual selection directly in `App::on_key` (`pane.clear_visual()`), not through a new `Action`:
  `Keymap`'s own test (`check_nothing(&["5<Esc>", "g<Esc>", "<Esc>"])`) asserts a bare Esc produces no action, and
  routing it through `Action` would break that existing contract. Opening a different view also clears the pane
  being left (`App::open`), so a stale selection never resurfaces on revisit — bonito has no `gv` to resume one.
- [WHY] `run<B: Backend>`'s loop must stay generic over `TestBackend` (what every app/ui test drives it with) and
  `CrosstermBackend<Stdout>` (the real terminal), but only the latter can take a raw OSC 52 write — a `B:
  std::io::Write` bound fails to compile for `TestBackend`-driven tests. A local `RawWrite` trait (default method
  returns `None`; `Some(self)` only for `CrosstermBackend<W: Write>`) is the fix: `TestBackend`'s empty impl just
  takes the default no-op.
- [WHY] `ui.rs` crossed the 800-line soft ceiling once the selection-highlight rendering landed; its inline test
  module was split into `src/ui/tests.rs` to match every other sizeable module (`view.rs`, `keymap.rs`, `app.rs`)
  rather than logged as a `[KEPT]` exception, since nothing about the file's size is deliberate.

