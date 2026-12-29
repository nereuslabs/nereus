<div align="center">
  <img src="assets/logo.svg" width="128" height="128" alt="Nereus lighthouse" />

  <h1>Nereus</h1>

  <p>An open-source, terminal-first programming mentor written in Rust.</p>

  <p>
    <a href="https://github.com/nereuslabs/nereus/releases/tag/v0.3.0">Alpha release</a> ·
    <a href="https://nereuslabs.github.io/landing/">Project website</a> ·
    <a href="https://github.com/nereuslabs/nereus/issues">Issues</a>
  </p>
</div>

Nereus helps learners practice programming through exercises and Socratic questions. The Rust workspace contains the learning engine, terminal cockpit, and six teaching roles: Diagnostic, Coach, Tutor, Examiner, Librarian, and Adversary. The [architecture guide](docs/ARCHITECTURE.md) explains how these components fit together.

## Try Nereus

**Released alpha (v0.3.0).** After [installing the release](#install), run the deterministic terminal demo. It uses a test double for the language model and a mock exercise runner, so it needs no API key and simulates exercise results.

```sh
nereus --offline --demo
```

**Development preview.** The `develop` branch has a [browser exercise](playground/) that runs a bundled Rust guest through WASI Preview 1. Predict the result of `u8::checked_add` and compare it with the guest's output. Run the three preset cases from a local checkout. The development CLI also offers offline advisory code review and a read-only terminal cockpit:

```sh
cargo run --locked -p nereus-cli -- review --input rust --format text < submission.rs
cargo run --locked -p nereus-cli -- cockpit --source submission.rs
```

Follow [the roadmap](docs/ROADMAP.md) for planned work and see the [documentation index](docs/) for developer guides.

## Install

Download the archive and its matching `.sha256` file from the [v0.3.0 release assets](https://github.com/nereuslabs/nereus/releases/tag/v0.3.0).

| Platform | Release archive |
| --- | --- |
| Linux x86-64 | `nereus-v0.3.0-linux-x64.tar.gz` |
| macOS Apple Silicon | `nereus-v0.3.0-darwin-arm64.tar.gz` |
| Windows x86-64 | `nereus-v0.3.0-win32-x64.zip` |

On Linux, verify the download, extract the binary, and check its version:

```sh
sha256sum --check nereus-v0.3.0-linux-x64.tar.gz.sha256
tar -xzf nereus-v0.3.0-linux-x64.tar.gz
./nereus --version
```

On macOS, use `shasum -a 256 -c nereus-v0.3.0-darwin-arm64.tar.gz.sha256`. On Windows, compare the output of `Get-FileHash -Algorithm SHA256 .\nereus-v0.3.0-win32-x64.zip` to the published checksum before extracting and running `.\nereus.exe --version`. Run the demo with `./nereus` or `.\nereus.exe` from the extracted directory, or add the binary to your `PATH`.

## Contribute

Build from source with the stable Rust toolchain, then try the offline demo and run the test suite:

```sh
git clone --branch develop https://github.com/nereuslabs/nereus.git
cd nereus
cargo run --locked -p nereus-cli -- --offline --demo
cargo test --locked --workspace
```

Read the [contribution guide](CONTRIBUTING.md) and [development guide](docs/DEVELOPMENT_GUIDE.md). Open pull requests against `develop`.

## License

[MIT](LICENSE)
