# Fixtures

- `hello.elf`, `data.elf` (+ `.c`): built for bonito.
- `*.json` (`functions`, `decompile-main`, `graph-hello`, `unpack-*`, …): kuna 1.1005 output recorded on the
  fixtures above; absolute paths in `binary` / `output` are replaced by neutral ones.
- `upx_packed_x86_64` (+ `.provenance`), `dyld_cache_arm64e/`: copied unmodified from
  [kuna](https://github.com/Noelo-Lab/kuna) v1.1005, `decompiler/crates/kuna-analysis/tests/fixtures/`. kuna's own
  files are Apache-2.0, but that is not a licence for the first one: it is a UPX 3.96-packed third-party crackme
  (`snake`) whose own licence is not stated upstream, vendored by kuna as test data. It stays here only as test data;
  remove it if its owner asks. The second is a synthetic two-image arm64e dyld shared cache (`libcaller`,
  `libcallee`) with its sub-cache and `.symbols` file. Both are only ever handed to kuna as data, never run.
  sha256: `upx_packed_x86_64` `907b4dc30be0c0e53fda3ad1905ef3d804735a472f1c9484d3cfb5d3180e26c1`,
  `dyld_shared_cache_arm64e` `a39dfe7206bb1e0383c80af0ee195f209fe7468c090a6a1c1538470152de91a8`.
- `fid_audit_x86_64` (+ `.c`, `.fid`, `fid_audit.provenance`): copied unmodified from the same kuna directory (Apache-2.0,
  kuna's own two-function C source). `fid_audit_x86_64` is that source linked and stripped (`sub_401000` is
  `audit_mix`, `sub_401020` is `audit_fold`); the `.fid` is the database `kuna fid build` made from its object file.
  sha256: `fid_audit_x86_64` `f19f07b9bd55dfd78875cfaf1e50b4e12ead93dd1e4111b04d9e2cbabc6da702`, `fid_audit_x86_64.fid`
  `8961b786d12b5c0220e17572d34eaf4d6caf004b12e17ee1460f2f6aba58ef17`.
- `rea/*.json`, `rea/version.txt`: `rea-agents` 7.1.0 output recorded with `REA_KUNA_COMMAND` set to the pinned kuna
  1.1005 (kuna's own 1.1000-verified check passes, reporting 1.1005 unverified) on `hello.elf`, a disposable
  `XDG_CACHE_HOME`. `providers.json` (`rea providers --json`), `doctor-kuna.json` (`rea doctor --provider kuna
  --json`), `function-main.json` (`rea function hello.elf main --provider kuna --json`, exit 0), and
  `function-missing-error.json` (the same on a name kuna has no function for, exit 1: REA's typed
  `{code, category, message, retryable, remediation}` error on stdout). Absolute paths are replaced by neutral ones.
