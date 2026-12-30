# 🛠️ Nereus 2.0 Development & Engineering Guide

## 1. Prerequisites & Environment Setup

Nereus 2.0 is built exclusively in **Rust** (2021 Edition).

### System Requirements
* **Rust**: Use the stable toolchain. The workspace CI uses stable Rust on Ubuntu.
* **Published binaries**: See the [installation guide](../README.md#install) for release platforms and archive checksums.
* **Git**: 2.30+ (with support for `git worktree`).

### Toolchain Installation
Install the official Rust toolchain via `rustup`:
```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
```

Verify your installation:
```bash
rustc --version
cargo --version
```

Add required components:
```bash
rustup component add rustfmt
rustup component add clippy
rustup target add wasm32-wasi  # For WebAssembly sandbox development
```

---

## 2. Repository Structure & Building

Clone the repository and inspect the workspace:
```bash
git clone --branch develop https://github.com/nereuslabs/nereus.git
cd nereus
```

### Build Commands
```bash
# Debug build (fast compile, development profile)
cargo build

# Optimized release binary
cargo build --release

# The compiled binary is located at:
./target/release/nereus --help
```

---

## 3. Offline-First Testing Discipline

The default workspace tests use stubs and local fixtures. Dependency setup can require network access, including the Rust and Node packages and Chromium used by the browser tests.

### Run the Offline CLI

Use the CLI's `--offline` flag to select `StubLLMClient`. The demo uses a mock exercise runner and writes session data to the SQLite file passed to `--db`.

```bash
scratch=$(mktemp -d)
cargo run -p nereus-cli -- --offline --demo --db "$scratch/demo.sqlite"
cargo run -p nereus-cli -- bench --offline
```

After Cargo dependencies are cached, add `--offline` before the `--` separator to keep Cargo offline as well.

### Running Test Suites
```bash
# Run the workspace targets and documentation tests used by CI
cargo test --workspace --all-targets
cargo test --workspace --doc

# Run tests for a specific crate (e.g. nereus-agents)
cargo test -p nereus-agents

# Run tests with backtrace on failure
RUST_BACKTRACE=1 cargo test -- --nocapture

# Run the workspace target tests with cached dependencies
cargo test --offline --workspace --all-targets
```

### Testing with the Deterministic Stub Client
Use `StubLLMClient` for deterministic responses in tests. The [LLM test suite](../crates/nereus-llm/tests/test_llm.rs) shows how to use its default, canned text, and canned JSON responses.

---

## 4. Coding Standards & Quality Gates

GitHub Actions runs these checks for pull requests and pushes to `develop` and `main`.

### 1. Code Formatting (`rustfmt`)
All code must adhere to the official Rust formatting rules:
```bash
# Check formatting without modifying files (CI check)
cargo fmt --all --check

# Automatically format all workspace files
cargo fmt --all
```

### 2. Linting & Idiomatic Checks (`clippy`)
Clippy warnings are treated as hard errors in CI:
```bash
cargo clippy --workspace --all-targets -- -D warnings
```

Common Clippy invariants enforced:
* Prefer explicit pattern matching over `unwrap()`.
* Document all public crate APIs (`#![warn(missing_docs)]`).
* Use `anyhow` for top-level application errors and `thiserror` for library domain errors.

---

## 5. Git Worktree Management for Modules

Nereus uses Git Worktrees to isolate development across modular crates. This allows multiple features to be developed simultaneously in independent working folders.

### Creating an Isolated Worktree
```bash
# Create a worktree under worktrees/ for a specific crate feature
git worktree add ../worktrees/sandbox-wasm -b feat/sandbox-wasmtime develop

# Navigate to the isolated worktree
cd ../worktrees/sandbox-wasm
```

### Best Practices for Worktree Isolation
1. **Scope Commits to One Crate**: Keep changes strictly localized to the target crate under `crates/<crate-name>/`.
2. **Never Edit Common Types Without Sync**: If modifying `crates/nereus-core/`, ensure downstream crates are updated and verified across all active branches before opening a PR.
3. **Clean Up When Merged**: Run this from the original repository checkout.
   ```bash
   git worktree remove ../worktrees/sandbox-wasm
   ```

---

## 6. Conventional Commits Specification

All commit messages in the repository and across all pull requests must strictly follow the **[Conventional Commits 1.0.0](https://www.conventionalcommits.org/)** specification:

```text
<type>(<optional scope>): <description>

[optional body]

[optional footer(s)]
```

### Allowed Types
* `feat`: A new feature, agent, or subsystem capability.
* `fix`: A bug fix or state machine transition correction.
* `docs`: Documentation updates, architecture specs, or wiki sync.
* `refactor`: Code restructuring without functional or behavioural changes.
* `test`: Adding or correcting offline tests and benchmarks.
* `chore`: Build system, CI workflow, or dependency bumps.

### Example Commits
```text
feat(sandbox): implement Wasmtime fuel consumption and memory bounds

fix(fsm): prevent duplicate topic advancement on examiner retry

docs(architecture): add Mermaid sequence diagram for tutoring loop
```

---

## 7. Environment Variables Reference

| Variable | Default Value | Description |
| :--- | :--- | :--- |
| `NEREUS_API_KEY` | Unset | OpenRouter API key. Preferred by the learning session when both OpenRouter key variables are set. |
| `OPENROUTER_API_KEY` | Unset | Alternative OpenRouter API key for the learning session. Preferred by `bench` when its model selects OpenRouter. |
| `ANTHROPIC_API_KEY` | Unset | API key for `bench` when its model selects Anthropic. |
| `NEREUS_DB_PATH` | `~/.nereus/nereus.db` | Path to the SQLite session database. The `--db` argument takes precedence. |
| `RUST_LOG` | `error` | Tracing filter for the CLI. |

Use `--offline` for the demo and `bench --offline` for the benchmark. The benchmark's `--model` argument defaults to `stub`. A learning session without either OpenRouter key uses the deterministic stub.

---

<div align="center">
  <sub>Nereus Labs Development Guide • v2.0 • MIT License</sub>
</div>
