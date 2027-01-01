# MCP add-on (not built yet)

Photorust builds and runs without Blood. This folder will hold the MCP server, with no editing logic.

## Pinned toolchain

Blood 0.0.30, installed in `~/.local/blood` from the GitHub release archive
`blood-0.0.30-linux-x86_64.tar.gz`, SHA256
`634709a5df3dcea0b6922ad6d48c426cfe92987f1457c4a13e678ab4915cf1ab`.
Needs glibc 2.27+, Clang 16+ and a Haswell or Zen CPU or newer.

## Proof test

`proof/test.sh` builds a Blood MCP server that serves stdio and calls a small Rust program.
It runs one child process per call. A long-lived pipe or socket session is not proven yet.
