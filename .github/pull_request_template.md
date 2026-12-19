## What and why

## How it was checked

- [ ] `cargo test --release --workspace` (say which tests were skipped, and why)
- [ ] A test for the change (`tests/front.rs` or `tests/c/`)
- [ ] `CHANGELOG.md` and `docs/CONFORMANCE.md` updated where they apply
- [ ] C11 behaviour unchanged (a C23 feature is gated on `-std=c23`)
