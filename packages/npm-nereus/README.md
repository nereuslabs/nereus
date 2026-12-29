# Nereus npm launcher

This directory contains the npm wrapper for the Nereus terminal CLI. Use the
[GitHub release](https://github.com/nereuslabs/nereus/releases/tag/v0.3.0)
to get the published v0.3.0 binaries.

The package name is `@nereuslabs/nereus`, and the installed command is
`nereus`. Public npm availability is separate from the checked-in wrapper.

## Release archives

| Platform | Architecture | v0.3.0 archive |
| --- | --- | --- |
| macOS | Apple Silicon | `nereus-v0.3.0-darwin-arm64.tar.gz` |
| Linux | x86-64 | `nereus-v0.3.0-linux-x64.tar.gz` |
| Windows | x86-64 | `nereus-v0.3.0-win32-x64.zip` |

The installer verifies the release archive's pinned SHA-256 before extraction.
It uses `tar` on macOS and Linux and Windows' `tar.exe` for the ZIP.
Installation fails if it cannot obtain a binary for the selected platform.
When updating the package version, update the platform list and checksums from
that version's published release.

## Test a local package

From this directory, pack the wrapper, install the resulting tarball into an
empty project, and run `nereus --version` from that project's `node_modules/.bin`.
The default postinstall downloads the corresponding GitHub release archive.
This verifies a local package build.
Run `npm run test:release` to exercise this path in an isolated project. It
downloads the pinned GitHub release archive during postinstall and verifies
that both the installed binary and npm command print the expected version.
The package workflow runs this check on Linux x86-64, Apple Silicon and Windows
x86-64 for PRs touching the wrapper. The loopback-only `npm run test:installer`
checks archive extraction and failure behavior without a release download.

For development, `NEREUS_LOCAL_BIN` specifies a local binary fallback,
`NEREUS_BIN_PATH` selects an explicit launcher binary, and
`NEREUS_SKIP_DOWNLOAD=1` skips the postinstall download. A mirror specified by
`NEREUS_DOWNLOAD_URL` must serve the exact pinned release archive.

[MIT License](LICENSE)
