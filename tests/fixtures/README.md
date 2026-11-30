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
