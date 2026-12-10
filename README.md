# bonito

A terminal UI for [kuna](https://github.com/Noelo-Lab/kuna), the agent-first Rust decompiler.

> Early days: nothing usable yet. Work is tracked in [issues](https://github.com/atirelli3/bonito/issues).

## Install

Once a release exists (none yet — see the banner above), these fetch the latest `bonito` and the
kuna it pins, verified against each release's own sha256 sums, into `~/.local/bin`:

```sh
curl -fsSL https://raw.githubusercontent.com/atirelli3/bonito/main/install.sh | sh
```

```powershell
irm https://raw.githubusercontent.com/atirelli3/bonito/main/install.ps1 | iex
```

Override the install directory with `BONITO_INSTALL_DIR` (`$env:BONITO_INSTALL_DIR` on Windows).

## Build

```sh
cargo build --release   # -> target/release/bonito
bash scripts/gate.sh    # fmt, clippy, tests + coverage (needs cargo-llvm-cov)
```

## Contributing

Workflow, gates and conventions live in [CLAUDE.md](CLAUDE.md).

## License

Apache-2.0 — see [LICENSE](LICENSE).
