# Contributing

See [CONTRIBUTING.md](../CONTRIBUTING.md) at the repository root — it covers
setup, layout, guidelines, and the PR process. Highlights:

- Everything desktop-side is **Rust**; the website is the only HTML/JS.
- Models propose actions; OpenDive validates and executes them. New action
  types must go through `AgentAction` + the permission engine.
- Never log or persist secrets.
- `cargo fmt`, `cargo clippy`, and `cargo test --workspace` must pass.

Good first issues are labeled `good first issue`; help wanted is under
`help wanted`.
