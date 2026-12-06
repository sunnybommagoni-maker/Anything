# Contributing to Anything

Thank you for contributing to **Anything** — an open-source, privacy-first, local-first universal file-sharing ecosystem.

## Principles

Every change must uphold these non-negotiable engineering principles:

1. **Local-first, zero mandatory cloud**: Ordinary local network transfers must work with zero internet access or external servers.
2. **No invented cryptography**: Use established primitives (`ed25519-dalek`, `x25519-dalek`, `chacha20poly1305`, `hkdf`, `sha2`, `blake3`, or BouncyCastle equivalents on JVM/Android).
3. **User-controlled permissions**: Never silently browse, expose, or accept files without explicit user configuration or consent.
4. **Streaming & bounded memory**: Never load entire large files into memory. Transfers must stream in bounded chunks.
5. **No faked support**: Document platform limitations honestly and provide explicit fallback mechanisms instead of stubbing buttons.
6. **Verified changes**: Update `DEVELOPMENT.md` and `CHANGELOG.md`, and run tests before proposing PRs.

## Development Workflow

1. Fork the repository and create a branch from `main`.
2. Review [DEVELOPMENT.md](DEVELOPMENT.md) and [docs/architecture/overview.md](docs/architecture/overview.md).
3. Run workspace checks:
   - Rust workspace: `cargo test --workspace`
   - Frontend packages/apps: `npm ci && npm run test && npm run build`
   - Android (with SDK configured): `cd apps/android && ./gradlew testDebugUnitTest`
4. Keep commits focused, modular, and well-documented.
5. Open a Pull Request using the PR template and link any relevant issue.
