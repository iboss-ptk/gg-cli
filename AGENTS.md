# AGENTS.md

## Cursor Cloud specific instructions

This is a minimal Rust CLI project (`gg`). The Rust toolchain (rustc, cargo, clippy, rustfmt) is pre-installed via rustup.

### Key commands

| Task | Command |
|------|---------|
| Build | `cargo build` |
| Run | `cargo run` |
| Test | `cargo test` |
| Lint | `cargo clippy` |
| Format check | `cargo fmt -- --check` |
| Format fix | `cargo fmt` |

### Notes

- No external services or databases are required.
- The project uses Rust edition 2021 and currently has no third-party dependencies.
- The `.cursor/plans/` directory contains a design plan for future CLI features (Google Sheets agent CLI) but no code has been implemented yet beyond the hello-world scaffold.
