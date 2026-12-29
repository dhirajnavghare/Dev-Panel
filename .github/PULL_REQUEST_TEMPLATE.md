## Summary

Describe what changed and why.

## Related Issue

Closes #

## Verification Checklist

- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy --workspace --all-targets --all-features -- -D warnings` passes
- [ ] `cargo test --workspace` passes (with new tests covering changed behavior)
- [ ] Documentation updated (and `CHANGELOG.md` under `[Unreleased]` if user-visible)

## Security Checklist

- [ ] No untrusted command auto-executes without explicit approval (`approved = false`)
- [ ] No automatic `sudo` invocation added
- [ ] No raw shell history or unredacted secrets persisted or logged
- [ ] Network listeners remain loopback-only (`127.0.0.1`) by default
- [ ] Any new `unsafe` block includes a `// SAFETY:` justification
