# Nereus distribution

## Released binaries

[GitHub Releases](https://github.com/nereuslabs/nereus/releases/tag/v0.3.0) is the
public download for v0.3.0. Download the archive and its matching `.sha256`
file. Verify the digest before extracting, then run `nereus --version` (or
`nereus.exe --version` on Windows).

| Platform | Published v0.3.0 archive |
| --- | --- |
| Linux x86-64 | `nereus-v0.3.0-linux-x64.tar.gz` |
| macOS Apple Silicon | `nereus-v0.3.0-darwin-arm64.tar.gz` |
| Windows x86-64 | `nereus-v0.3.0-win32-x64.zip` |

For a source install from the Git tag, use
`cargo install --git https://github.com/nereuslabs/nereus.git --tag v0.3.0 nereus-cli`.
See the [project README](../README.md) for first-run and contribution guidance.

## Shell installer from a checkout

On a Unix host with a matching release archive, run the checked-out
[installer](../scripts/install.sh):

```sh
NEREUS_VERSION=v0.3.0 sh scripts/install.sh
"$HOME/.local/bin/nereus" --version
```

It defaults to `~/.local/bin`. Set `NEREUS_INSTALL_DIR` to choose a different
directory, and invoke the installed binary there if it is outside your PATH.
The script verifies SHA-256 against the matching GitHub release checksum before
extracting a downloaded archive. An archive mirror set through
`NEREUS_DOWNLOAD_URL` must provide those same bytes. A local development
binary selected with `NEREUS_LOCAL_BIN`, or found in the checkout after a
download failure, is a source-build path.

## Package-manager distribution

The repository contains the [npm wrapper](../packages/npm-nereus/README.md) and
[Homebrew formula](../Formula/nereus.rb). The npm package is
`@nereuslabs/nereus` and its command is `nereus`. The wrapper verifies the
published archives against pinned hashes. The formula uses the published
Apple Silicon and Linux x86-64 tarballs and their hashes.

Public npm and Homebrew tap installation were unavailable in the v0.3.0
verification. For development, pack the wrapper with `npm pack` and install
that file in an empty project. Run `npm run test:installer` from the wrapper
directory to verify the loopback failure cases without public release downloads.

## Release workflow

The [Release workflow](../.github/workflows/release.yml) builds native binaries
and attaches archives and per-file SHA-256 checksums to GitHub Releases when a
release tag is pushed. The list of targets in the workflow describes build
intent. Confirm the actual assets and checksums for each released tag before
advertising a platform or updating a package-manager manifest.
