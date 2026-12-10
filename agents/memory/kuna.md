# kuna and REA — memory

Facts about the two engines bonito drives, researched 2026-11-24 against kuna v1.1005 and REA 6.10.1. Re-verify with
`kuna <cmd> -h` / `rea <cmd> --schema` before relying on a field. Tags as in `decisions.md`.

## kuna CLI contract
- [WHY] bonito spawns the `kuna` binary and parses stdout (`--json`); diagnostics go to stderr; exit 0 ok, 1 failure,
  2 usage error. Every subcommand's `-h` prints its own JSON shape.
- [WHY] User-facing commands with `--json`: `functions` (`--summary`), `decompile` (`<name>` or `<0xaddr> --addr`),
  `decompile-all` (`--functions`, `--filter`, `--omit`), `disassemble` (name | addr | `0xA-0xB`), `read` (hexdump),
  `raw-pcode`, `xrefs --to|--from`, `strings`, `crypto`, `blobs`, `unpack` (`--list`), `catalog`, `modes`, `docs`,
  `fid query`. `decompile-project` writes a folder (`--stream --progress` adds NDJSON `index.jsonl` + `.streaming`).
  `decompile-graph` is always JSON (`schemaVersion: 4`): the call graph.
- [WHY] There is no `function-info` or `callgraph` subcommand (internal modules only): the graph is `decompile-graph`.
- [WHY] A name is resolved as a symbol before an address, so `abc` is never `0xabc`; `--option NAME VALUE` is
  repeatable, an unknown name exits 2. `catalog --json` (an array, ~243 options) is not complete and `values` is a
  description string, not a type.
- [WHY] Only `decompile-graph` and `.streaming` carry a schema version. Parse leniently (ignore unknown fields,
  `Option` for optional ones) and warn when `kuna --version` differs from `kuna-version`.

## Driving kuna safely (src/kuna.rs)
- [WHY] The analysed binary is only ever an argument to kuna, never the program, and always an absolute path (a
  relative `-x` could be read as a flag). bonito sends addresses as selectors (`0x201140 --addr`), never a name taken
  from the binary.
- [WHY] Everything kuna prints that traces back to the binary (names, aliases, messages, mnemonics, C text, stderr) is
  attacker-controlled: it is cleaned as it is parsed (`Text` / `Code` in `src/kuna/text.rs`, `printable` for stderr):
  control characters and bidi overrides become spaces, names and messages are capped. Never add a string field to the
  JSON types as a plain `String`.
- [WHY] kuna exits 0 and prints loader repairs on stderr ("ELF section table unusable"): the answer is degraded.
  `Reply.notes` carries that stderr; the UI must show it. A mid-function address also decompiles with a note, and
  `disassemble` of one has `target.name == None`.
- [WHY] Parsing is strict on the keys bonito relies on (`functions`, `size`, `warnings`, `instructions`, `truncated`):
  a kuna that renames one must fail loudly, not read as "0 functions". Unknown keys are ignored.
- [WHY] Executable lookup: `--kuna` / `BONITO_KUNA` must exist or it is an error; `PATH` entries that are relative
  are skipped (a `kuna` in a sample directory must never run) and non-executable files are skipped.
- [WHY] `kuna functions` has no watchdog (`--max-fn-seconds` exists on `decompile*` only), so `run` bounds every call:
  300 s, 64 MiB of stdout (4 KiB for `--version`), 64 KiB of stderr kept (the rest is read and dropped so kuna never
  blocks on a full pipe). A reader thread stops at the cap; the wait loop polls every 10 ms until kuna has exited
  **and** both readers are done, so a helper that keeps the pipes open after kuna exits hits the deadline too, and
  kills kuna on the deadline, the cap or `Kuna::cancel` (a sticky flag: the app calls it on quit, then joins its
  workers, so no kuna outlives bonito). A stopped call's reader threads are not joined (the pipes may stay open).
  A failed kill, a read error, a reader panic or a failed `try_wait` is an error, never a truncated answer.
  On Unix a stopped call also SIGKILLs kuna's whole process group first (`kill_group`, #63), so its helpers die and
  stop holding the pipes. Ceilings: a helper that left the group (`setsid`) survives; a leader reaped long ago
  whose group has emptied could have its pid reused (window <= the deadline). The pid is guarded `> 1`: `kill(0)`
  is bonito's own group and `kill(-1)` every process the user owns. Windows kills only kuna itself (job object: #66).
- [WHY] kuna runs with `env_clear()` plus an allowlist (`PATH HOME SYSTEMROOT LANG LOCALAPPDATA`, four `XDG_*_HOME`
  names, `LC_*`, `KUNA_*`), so bonito's tokens and cloud keys never reach a process that parses a hostile binary.
  Relative and empty `PATH` entries are dropped: a helper kuna spawns by name must not find a planted file in its cwd.
  `XDG_RUNTIME_DIR` stays out (agent and keyring sockets). This is not a sandbox: `HOME` and the filesystem stay
  reachable. The Windows allowlist is proven by CI: the real-kuna tests in `src/kuna/tests.rs` run ungated on the
  Windows job, so `USERPROFILE` `WINDIR` `SYSTEMDRIVE` `PATHEXT` are not needed.
- [WHY] kuna's cwd and its `TMPDIR` / `TMP` / `TEMP` are one private directory per session (`src/kuna/scratch.rs`):
  `bonito-<pid>-<nanos>-<n>` under the temp directory, made with mode 0700 and never reused (an existing path,
  planted or not, is skipped), owned by `Kuna` and removed when it drops, so `--version` already runs in it. The temp
  variables bonito inherited are not passed on; a relative `$TMPDIR` is `Error::Scratch`, not a fallback, and so is a
  directory that vanishes mid-session (a temp reaper), which would otherwise read as "kuna not found". Mode 0700 is
  Unix only: on Windows the directory takes the temp directory's ACL, so it is private only while `%TEMP%` is
  per-user (the default). A directory that cannot be removed on drop is named on stderr (bonito has given the
  terminal back by then); a crash or SIGKILL of bonito leaves it behind (SIGTERM / SIGHUP clean up since #64, except
  during startup, before the loop).
- [USER-YES] (2026-11-24) On Unix kuna starts in a session of its own (`detach` in `src/kuna.rs`), so it has no
  controlling terminal: `/dev/tty` fails (ENXIO) and `TIOCSTI` keystroke injection into bonito's input is closed.
  kuna (same user) can still write to the terminal's device file by path, so this is not a sandbox. std's
  `CommandExt::setsid` is still nightly (rust-lang/rust#105376), so this is the repo's only `unsafe`: a `pre_exec`
  closure that calls a hand-declared `safe fn setsid()` (no `libc` crate). It costs the posix_spawn fast path, which
  does not matter at one spawn per request. kuna also leads its own process group, which `stop_child` kills (#63).
  Side effect: kuna no longer gets the terminal's SIGHUP, so bonito catches SIGHUP / SIGTERM itself and cancels kuna
  (#64). On Windows kuna starts with `CREATE_NO_WINDOW` (#65): a hidden console of its own, so it cannot open bonito's
  `CONOUT$`. Not `DETACHED_PROCESS`: a console process inherits its parent's console by default and "the system creates
  a new console when it starts a console process" (MS docs), so a helper kuna starts would open a visible window
  (our inference from those two lines; the docs do not state it). No test can show it: only the Windows CI job runs the
  real-kuna tests with the flag. Not a sandbox (`AttachConsole` stays possible). The
  tests prove the process group everywhere on Unix and the session id on Linux (`ps -o sid` is not portable to macOS).

- [WHY] `locate(explicit, analysed)` refuses (`Error::BinaryIsKuna`) when the kuna to run is the file to analyse,
  comparing canonical paths, **before** the `--version` probe: the probe runs the file, so `bonito --kuna X X` would
  have executed the sample. A hard link or a copy is not caught. Every path printed in a `kuna::Error` is `{:?}`
  (escaped): `--kuna` and `BONITO_KUNA` are typed by the user but may come from a wrapper script.

## kuna performance and sessions
- [WHY] No persistent mode: `decomp_dbg` reads all of stdin before running (a batch runner, not a REPL), and there is
  no project cache. Every call reloads the image: seconds on small files, 80 s on a 147 MB one.
- [WHY] Load once with `decompile-all --json` or `decompile-project --stream`; `--jobs N|auto` parallelises (pool
  capped at 16); the watchdog defaults to `--max-fn-seconds 120`.

## kuna releases and pinning
- [USER-YES] (2026-11-24) bonito drives kuna by spawning its CLI, not by a cargo git dependency on its crates: they
  are `publish = false`, change nightly, need compiled SLEIGH specs, and a decoder panic on a hostile binary would
  take the TUI down.
- [WHY] Releases are nightly tags `v1.NNNN` with `kuna-vX-{linux-x86_64,linux-arm64,macos-arm64,macos-x86_64}.tar.gz`
  and `kuna-vX-windows-x86_64.zip`; no checksum file (GitHub's per-asset `digest` has the sha256). No Windows-ARM
  build: bonito runs the x64 one there under emulation.
- [WHY] `kuna-version` = the tested version on line 1, then one `<platform> <sha256>` per platform. `scripts/kuna.sh`
  verifies the download against those pinned sums, never against the digest GitHub reports next to the asset: that
  one would change with a re-uploaded asset. It uses `curl` (public release), so CI needs no token. It skips the
  cached `target/kuna` when `CI` is set. To bump: change line 1 and refresh the sums with
  `gh api repos/Noelo-Lab/kuna/releases/tags/vX --jq '.assets[] | "\(.name) \(.digest)"'`, then run the gate.
- [WHY] Git Bash's `tar` is GNU tar and can't read `.zip`: on Windows `kuna.sh` calls the system bsdtar
  (`%SYSTEMROOT%\System32\tar.exe`). The Windows path is only exercised by CI's `test (windows-latest)`.
- [WHY] AUR already ships `kuna-bin` (provides `kuna`); nixpkgs has no kuna.
- [WHY] `release.yml`'s `create` job publishes `kuna.sha256` (one `SHA  kuna-vVERSION-PLATFORM.EXT` line per platform
  pinned in `kuna-version`) as a release asset, for the installers (#17) to verify kuna without cloning the repo.
  It is mechanically derived from `kuna-version`, so bumping that file needs no separate update.

## REA (#14: `:rea CMD [ARGS..]`)
Built 2026-12-10 against `rea-agents` 7.1.0 (npm; `rea --help`'s catalog, `src/cliCommandNames.ts` upstream) on kuna
1.1005. `src/kuna/rea.rs` is the driver, `src/app/rea.rs` + `src/worker/rea.rs` the command and pane.
- [USER-YES] (2026-11-24) REA (`rea-agents`, Node >= 22, ~186 MB) is an optional second engine: found on PATH, never
  bundled, never fetched with `npx` at runtime.
- [WHY] REA runs kuna through `REA_KUNA_COMMAND` set to `Kuna.path` (never a user value): `Kuna::rea` adds it to the
  child's env on top of the existing allowlist, ELF and thin Mach-O only, not Windows. REA's verified kuna is 1.1000;
  bonito's pinned 1.1005 runs as an accepted-but-unverified release (`rea doctor --provider kuna` says so, exit 0).
- [USER-YES] (2026-12-10) An **exact-name allow-list**, not the `inspect-*` / `compare*` wildcards once proposed
  here: REA's command catalog has grown commands that drive live devices, browsers or tools under those same
  prefixes (`inspect-adb-device`, `inspect-web-page`, `inspect-electron-page`, `inspect-jeb-client`,
  `compare-wasm-interfaces`, …), so a wildcard would have let all of them through. The list (`src/kuna/rea.rs`,
  `NATIVE` + `GLOBAL`): on the open binary, through `--provider kuna`: `analyze function decompile instructions
  search xrefs trace`; with no target: `providers capabilities`, and `doctor` (also `--provider kuna`). Anything
  else, an empty command, or a user argument starting with `-`, is `Error::Refused` before anything spawns — the
  check lives in `rea_args` itself, not in a caller.
- [WHY] exit 1 writes REA's typed `{code, category, message, retryable, remediation: {action}}` error to **stdout**,
  not stderr (REA PR #121); `kuna::Error::Failed` carries that `stdout` (lossily decoded, not truncated) so
  `failed_as_rea` can parse it into one line: `rea: CODE: message (action)`. Every other `kuna::Error` variant
  `run` can return from a rea call is reworded ("kuna" → "rea") by `reworded`; the catch-all is only for variants
  genuinely unreachable from this path (`NotOnPath`, `BadPath`, `BinaryIsKuna`, `NotKuna`, `Parse`, `Reported`,
  `Refused`, `Spawn` — `Spawn`'s own message already names the real path, not "kuna").
- [USER-YES] (2026-12-10) **Windows: `:rea` is refused** ("rea needs Linux or macOS (or WSL2)"), `#[cfg(windows)]`
  on both `Kuna::rea` and `locate_rea`. WSL2 is unaffected: a Linux-target build run there is `cfg(not(windows))`.
- [WHY] `rea --version` prints a bare `X.Y.Z` with no program name to check against, so `locate_rea`'s
  `looks_like_a_version` only rejects output that is not even version-shaped — a weak guard, not an identity check.
- [WHY] `:rea` never goes through the generic kuna worker when freshly asked: `rea_command` inserts `Loaded::Loading`
  and sets `shown`/`focus` itself (skipping `ask()`, which has no cmd/args to run `:rea` with) and leaves the request
  for `start_pending_rea` to spawn on its own thread. The one case the generic worker *does* see a `View::Rea`
  request is a jumplist/mark revisit of an **evicted** pane — `worker.rs`'s `lines_of` refuses it ("run :rea again"),
  since the cmd/args are gone by then. `App::open`'s re-ask fallback is skipped for a `View::Rea` request still
  `Loading` (not evicted, not failed), or a background `:rea` revisited mid-run would get that same bogus refusal
  while the real job is still answering.
- [WHY] REA's JSON document (success path) is pretty-printed, then the **whole blob** is run through `kuna::multiline`
  before becoming pane lines: `serde_json::to_string_pretty` emits non-ASCII and most control characters (bidi
  overrides, zero-width characters, …) as raw UTF-8, not `\uXXXX`-escaped, so the sweep sees and cleans the real
  characters, keys included — not redundant with JSON's own escaping, which only covers `"`, `\` and ASCII C0.
- [WHY] A failed thread spawn or a missing kuna in `start_pending_rea` still resolves the pane `rea_command` already
  opened (`fail_rea`, `Loaded::Failed`), not just a status message: nothing else will ever answer that request
  number, and `evict()` never drops a `Loading` entry, so leaving it unresolved would be a permanent dead pane.

## Data and navigation views (#9)
Verified 2026-11-25 against kuna 1.1005 on `tests/fixtures/{hello,data}.elf` (recorded JSON next to them).
- [WHY] Keys that may be `null` are still required: `deserialize_with = "Option::deserialize"` (`error`, `stop_reason`,
  `Op.output`, `fixups_reason`, `entry`, `main`, `section`, `reachable_from_entry`), so a renamed key fails loudly and
  does not read as "no error". Unknown keys are ignored; counts nobody reads (`fixups`, `unwalked`, `overlaps`) are
  `Vec<IgnoredAny>`.
- [WHY] `xrefs --to` has no `--addr` ("unknown option") and kuna reads a name before an address, so a symbol named
  `0x201120` could answer for another function: `Kuna::xrefs` refuses a reply whose `target.address` differs
  (`answered_for`). `coverage.decoded` is false for data and unmapped addresses (an empty list there is not "nobody
  calls it"), `coverage.unwalked` lists code not decoded; `data_refs_coverage` is complete only for `none`,
  `chained-fixups`, `rebase-opcodes`, `dynamic-relocations`, `base-relocations`: `partial`, `unsupported` and any value
  bonito does not know are said in the notes.
- [WHY] `read ADDR --addr` and `raw-pcode ADDR --addr` list the whole function when one starts there. A `read` carries
  `fixups` (slots the loader rewrites, so the bytes shown are the file's), `fixups_coverage` / `fixups_reason` and
  `provenance[].source` (`file`, `zero-fill`, `repaired`, `unknown`) + `overlaps`: each is said in the notes.
- [WHY] `raw-pcode` exits 1 when an instruction does not lift, with `error` an **object** `{address, message}`,
  `stop_reason: "decode_error"`, `truncated: true` and the part that lifted on stdout (18 instructions at 0x2000b0).
  `run` drops stdout on exit 1, so the user sees `kuna exited with 1: error: cannot lift instruction at …` and loses the
  partial listing (`// ponytail:` in `Kuna::pcode`). The `error` / `stop_reason` notes are for an exit 0.
- [WHY] `strings`, `crypto`, `blobs` carry `scanned`: `sections`, or `segments` when the section table is unusable
  (no stderr note!). Then "no strings found" may be a packer's data: said in the notes ("unpack first"). A crypto
  immediate row has `xrefs_count: 0` yet lists its function: use `functions`. `strings` also lists junk fragments of
  other data (a gzip blob gives `()-JUH`), with no function.
- [WHY] `functions --summary`: `reachable_from_entry` is `null` with no entry point or a packed image; `warnings` is an
  array of strings that kuna also prints on stderr (said once); a failure exits 1, so `error` is read only on exit 0.

## Options, modes and docs (#10)
Verified 2026-11-25 against kuna 1.1005 (recorded subsets in `tests/fixtures/{catalog-sample,modes,docs-topics}.json`).
- [WHY] `catalog`, `modes` and `docs` take no binary and need no image (milliseconds): bonito loads them once on a thread
  of their own (`worker::spawn_reference`), not on the worker, so the worker's message order stays what its tests pin.
- [WHY] A catalog row is `{option, values, default, tier (core|analysis|transform), summary, use_when, ..}`, every one of
  the 243 `values` an array of strings; an entry like `<directory>` means free text (`objcsdk`: `["<directory>","off"]`).
  `destructive_as_default`, `strength`, `rewind` exist and are unused. `modes --json` is `{modes:[{name, summary,
  automatic, overrides:[{option,value}]}]}`: auto (automatic, sets `ctypes on`), reliable (no overrides), aggressive (46),
  fast (5). `docs --json` lists 5 topics (cli 320 KB, options 905 KB, agents, phases, modes); `docs TOPIC` is plain text;
  `docs --all` (1.27 MB) is not used. Summaries can be 12 000 characters long: `Text` cuts them at 1024, unmarked.
- [WHY] `--option NAME VALUE` (repeatable) and `--mode M` are on `decompile` (also `xrefs`, `strings`…), **not on
  `functions`**: bonito sends them to `decompile` only. `--mode auto` is the same as omitting `--mode` (byte-identical
  output), so `:mode auto` clears the mode. Option names and mode names are case-sensitive and kuna refuses a wrong
  case loudly (`option NameStyle: Unknown option (did you mean "namestyle"?)`, exit 2); an unknown name exits 2, a bad value
  exits 1 (`option namestyle: namestyle must be "angr" or "ghidra"`), an unknown mode exits 2 listing the known ones.
  Explicit `--option` values win over the mode preset; mode + options all apply together.
- [WHY] On `hello.elf`'s `main`: `namestyle ghidra` renames `v1` to `xVar1`, `--mode reliable` prints `int4 main(void)`,
  `realtypes off` adds `xunknown4`: the real-kuna tests use these.
- [WHY] Two catalog options take paths: `objcsdk <directory>` reads `.h` files under it and `kernelcache-boot <path>` reads
  a file or directory; neither writes. bonito refuses a value starting with `//` or containing `://` (a Windows UNC path
  would make kuna open a share), and any value starting with `-` (so a negative number cannot be set).
- [WHY] kuna's stderr is cut to 300 characters (`STDERR_LIMIT`): a progress line before `error: option …` could hide the
  reason. No such line was seen.
- [WHY] On Windows `kuna docs TOPIC` prints CRLF line endings (found by the Windows CI job; Linux and macOS print LF).
  `text::multiline` reads a CRLF as a newline and still turns a lone CR into a space, or every doc line ends in a stray
  space. Only the Windows job can show this: run plain-text kuna output through `multiline`, never `str::lines` alone.

## Call graph (#12)
Verified 2026-11-25 against kuna 1.1005 on `tests/fixtures/hello.elf` and `/bin/ls` (recorded: `graph-hello.json`).
- [WHY] `decompile-graph` is JSON always and **refuses `--json`** (exit 2, "--json is not a decompile-graph option"):
  `Kuna::graph` builds its argv with `query_args`, which no longer appends `--json`; `query` adds it for every other call.
- [WHY] Every function is a node and every edge is listed whatever is decompiled: hello gives 4 nodes / 4 edges and
  `/bin/ls` 225 / 306 with `--addr`, with `--functions <nothing>` and with no filter. An unfiltered run decompiles every
  function (a whole-program decompile), so bonito sends `--addr <the function asked> --max-fn-seconds 1`: 0.1 s on
  `/bin/ls`, nothing on stderr. The per-node `error` of that one decompile is not read: it cannot change an edge.
- [WHY] Shape: `{schemaVersion: 4, binary{..}, functions[{address, name, size, kind, isEntryPoint, hasIndirectCalls,
  forwardsTo, ..}], edges[{callerAddress, calleeAddress, kind, calleeOrder}]}`. Node `kind` is `normal`, `thunk` or
  `import` (84 thunks and 91 imports in `/bin/ls`); edge `kind` is `call`, `jump` or `data`. The address is the key: a
  thunk and the import it forwards to share a name. Calls through a pointer are **not edges** (`hasIndirectCalls` says a
  node makes some), so "no callers" means no *direct* ones. `forwardsTo`, `size` and the header counts are not read.
- [WHY] `schemaVersion` is read before the body (`Header`, then `Graph`): a newer schema that also renames keys is still
  named as a schema change and not as a parse error. Every other key bonito reads is required, so a rename fails loudly.
- [WHY] The graph does not depend on `:set` options or on which function is shown: the worker loads it once per session
  (`Option<Graph>`, `worker::graph::graph_lines`), every view is built from it, and a failed load is not kept, so the
  next `gc` retries. kuna's stderr from that one load is told with the answer that loaded it, not repeated.

## Whole-binary export (#11)
Verified 2026-11-25 against kuna 1.1005 on `tests/fixtures/hello.elf` and `/bin/ls` (real `.streaming` samples are in
`src/kuna/export.rs`'s tests).
- [WHY] `decompile-project <bin> --stream -o DIR` writes `<binary file name>.c` `.h` `.asm`, `README.md` and `index.jsonl`
  in one load; stdout is one "wrote …" line. `/bin/ls`: 0.73 s for 134 functions (its other 91 are imports and thunks),
  against 0.19 s for one `decompile` and 0.08 s for `functions`: the cache pays on big binaries (80 s per call on the
  147 MB one). It reuses a folder that has files in it, so bonito only exports into one that is empty or new.
- [WHY] `index.jsonl` is append-only, one line per finished function and written *after* its block in the `.c`:
  `{seq, name, addr:"0x…", size, c_offset, c_len, error}` (`error` is null on success and a key bonito requires). The
  order is completion order (`_start, main, square, add`), not address order. Every block starts with
  `// Function: <name> @ 0x<addr>`; bonito serves a block only when that line names the address asked for.
- [WHY] `.streaming` is one JSON line, schema 1: `phase` (`loading`, `decompiling`, `finalizing`, `failed`), `pid`,
  `functions_total` (null while loading), `functions_done`, `functions_failed`, `error`, timing keys bonito ignores.
  It exists only while the export runs, so its absence is the end marker. A load failure (a junk file) exits 1 with
  `phase: failed` and the reason in `error`; bonito reads it to say why. A newer schema is named as such before the
  body is read; a renamed count fails loudly.
- [WHY] kuna prints `[kuna --stream] serial run; --jobs auto uses every core` on stderr of every normal export: it is
  not a problem and is dropped from the notes. Any other stderr (loader repairs, per-function warnings) means the
  export may be degraded: it is not published, and the status line says what kuna said.
- [WHY] **The export's C text is not the per-call text.** It types call arguments callee-first with the whole binary in
  view: hello `main` is `void main(void)` against `int main(void)` per call, and 5 of 25 `/bin/ls` functions differ
  (20 are identical). A view served from the cache says so in its note. `--jobs` would make it differ again, and
  multiplies RAM: the export is serial.
- [WHY] `Kuna::export` runs through the same `run` as every call (env allowlist, scratch cwd, process-group kill, the
  stop flag) with a 24 h deadline in place of 300 s. It refuses a non-empty folder, checks afterwards that `.streaming`
  is gone and `index.jsonl` is there, and counts the rows (a row with an `error` is a function kuna could not decompile).

## Unpack and FID (#13)
Verified 2026-11-30 against kuna 1.1005 on `tests/fixtures/{upx_packed_x86_64,dyld_cache_arm64e/,fid_audit_x86_64*}` (recorded
JSON: `unpack-*.json`, `fid-query-*.json`; the fixtures come from kuna's own tree, see `tests/fixtures/README.md`).
- [WHY] `kuna unpack <bin> -o OUT --json` writes the unpacked image to OUT; without `-o` it writes `<bin>.unpacked` next to the
  sample. **kuna writes through a symlink at `-o` and over a file already there** (a `victim` file behind a link became an
  ELF): bonito always passes a fresh path in its private cache folder, and `Kuna::unpack` refuses a path that exists
  (`symlink_metadata`, so a dangling link counts) or is relative. The packed fixture has `kuna functions` = exit 0, `count: 0`
  and an `error` ("try `kuna unpack`"): the function list fails and the status line says so, yet `:unpack` works; unpacked it
  lists 70.
- [WHY] A not-packed file exits 1 (`no UPX PackHeader found` + a `note:` line) and writes nothing; `--list` on a non-cache
  exits 2. `--image NAME` on a file that is **not** a dyld cache is silently ignored: exit 0 and the whole file is unpacked, so
  `Kuna::unpack` refuses the reply (`Unpacked.image` is none) and removes the file. `NAME` matches an install name by its stem or
  path; an ambiguous one (`lib`) is refused by kuna listing the close names, an index (`1`) is not accepted.
- [WHY] `unpacked_size` equals the written file's size for UPX (ELF, PE), NEOLite and a dyld image (checked; PKLITE has no
  fixture): a different size is an error naming both numbers and the file is removed, so a truncated file is never published.
- [WHY] `kuna fid query <bin> --db F --addr A --json`: one address gives `{status, instruction_boundary, entry_source,
  candidates:[{name, specific_hash_matches, code_unit_size_matches,..}], specific_hash_evidence?, reason?, ..}`. `status` is
  `single_candidate`, `ambiguous`, `no_match` or `unavailable` (`reason`: `too_short`, `mask_failed`,
  `decode_context_mismatch`); an address inside an instruction is `no_match` + `inside_instruction`; `identity_verified` is
  always false. Exit 0 whatever the status; exit 1 for a database that is missing, unreadable or does not apply.
- [WHY] A name from a hash is a **guess**: on `audit_fold` the full hash matches one name while the specific hash differs
  (`no_candidate_matches`), and flipping one hash byte still gives `single_candidate`. The view says "a guess, not an
  identification", shows whether the specific hash and the size agree, and a status bonito does not know claims nothing (no
  rows, no evidence line).
- [WHY] kuna reads the whole `.fid` into memory: `--db /dev/zero` reached 10 GB in 8 s and a FIFO blocks until the 300 s
  deadline, so `check_database` accepts only an absolute path to a regular file of at most 256 MiB, never a network location
  (two leading separators of either kind, any mix). A hostile `.fid` (huge counts, wrong version, truncated) failed fast and
  cleanly.

