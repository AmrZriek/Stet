# Reproducible build check, 2026-10-26

## Change

`crates/stet-desktop/build.rs` now passes `/Brepro` to the MSVC linker for the
desktop binary. Without it, link.exe writes the current time into the PE header,
so unchanged source produced different bytes on every relink. `/Brepro` replaces
that clock with a content hash.

## Method

The build script timestamp was touched (content unchanged) between builds to force
a fresh link. Each build used the same source tree, target directory and command:

```powershell
cargo build --release -p stet-v2-desktop --bin stet-v2-desktop --locked
```

The PE header timestamp was read at `e_lfanew + 8`; the whole file was hashed with
SHA-256.

## Results

| Build | PE timestamp | SHA-256 |
| --- | --- | --- |
| First release relink | 1839956093 | `684E3078DAFCF24651B47CA542D3CC4583A3192E8C0CCD041A157CB79B0707A1` |
| Second release relink | 1839956093 | `684E3078DAFCF24651B47CA542D3CC4583A3192E8C0CCD041A157CB79B0707A1` |
| First debug relink | 118369488 | `08E07D590CAF065E1A6D5A8A70486DDF8076CB0F34ED996DEFDB0F15941F9225` |
| Second debug relink | 118369488 | `08E07D590CAF065E1A6D5A8A70486DDF8076CB0F34ED996DEFDB0F15941F9225` |

## Scope

This proves that a relink of unchanged source in the **same checkout and target
directory** is byte-identical. It does not make a hash portable across different
target directories or source paths: absolute paths can still be embedded in the
binary. A build hash therefore continues to identify one captured artifact; build
identity claims should also record the source commit and target directory.
