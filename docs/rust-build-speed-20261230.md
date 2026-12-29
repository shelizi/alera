# Rust Build Speed On Windows, Measured 2026-12-30

State: the measured dev-only settings are applied on branch `perf/faster-rust-builds-20261230`. Direct Cargo builds use line-tables-only debug information and incremental compilation. Release-profile settings and outputs are unchanged. rust-lld is not adopted. After review, direct Cargo output remains the shared `<drive>:\c\t`; there is no measurement showing that sharing invalidates incremental compilation.

One step at a time, 3 jobs, a few lines of `room_outline.rs` changed before each step. The first measurement output was on `D:`, which is a hard disk; `F:` is an SSD. Other builds ran at the same time, so compare CPU time and memory first. "Build" is `cargo build -p alera-cli`, "test" is one filtered test of the `alera` program.

| Setting | Build: time / CPU / peak memory | Test: time / CPU / peak memory | Size after round 1 |
| --- | --- | --- | --- |
| Now | 199, 349, 411 s / 312-346 s / 7.5-8.0 GB | 320, 396, 434 s / 480-527 s / 10.1 GB | 4.4 GB |
| Line tables only | 224, 275, 267 s / 241-259 s / 5.6 GB | 314, 246 s / 361-384 s / 8.0 GB | 2.7 GB |
| Incremental | 276 s / 42 s / 4.5 GB | 335 s / 75 s / 6.1 GB | 20.4 GB |
| Line tables + incremental | 155 s / 28 s / 3.8 GB | 232 s / 44 s / 5.5 GB | 8.7 GB |
| Line tables + rust-lld | 291 s / 218 s / 5.6 GB | 313 s / 359 s / 8.1 GB | 2.7 GB |
| Line tables + incremental + rust-lld | 168 s / 27 s / 3.8 GB | 190 s / 44 s / 5.5 GB | 8.7 GB |

First build in an empty folder: now 446 s, 889 s CPU, 7.5 GB; line tables 367 s, 694 s CPU, 5.6 GB; the incremental first builds took 710 s (all debug data) and 447 s (line tables). The `build0` steps of `inc`, `dbginc`, `lld` and `inclld` in the raw results are first builds too, because the copy of the finished folder failed.

What this suggests, with one or two rounds for most rows:

- Line tables only: less memory, CPU and disk. Worth keeping.
- Incremental with line tables: CPU time falls by about 90% and memory does not rise. Worth keeping if old caches can be removed manually, because the folder grows quickly.
- rust-lld: no clear difference. Do not adopt without more rounds.
- With incremental builds most of the hard-disk time is not CPU work.

Not measured in the first matrix: sccache, several checkouts sharing one output folder, and most of round 2.

## Applied Settings

`prepare_windows_build_storage.ps1` writes a machine-local `.cargo/config.toml` that selects `<drive>:\c\t` and sets only `[profile.dev]` to `debug = 'line-tables-only'` and `incremental = true`. It also exports `CARGO_PROFILE_DEV_DEBUG` and `CARGO_PROFILE_DEV_INCREMENTAL` for native Cargo builds outside the checkout. It deliberately does not export `CARGO_INCREMENTAL`, because that variable would apply to every profile, including release. A user-level `CARGO_INCREMENTAL` or Cargo `build.incremental` value can still override the project profile and is never edited by the preparer.

`clear_windows_cargo_incremental_caches.ps1` is manual. Without `-Delete` it only lists `incremental` directories and their sizes; with `-Delete` it removes those listed directories and leaves non-incremental artifacts in place. It does not run during preparation.

## Validation On F:

The applied settings were validated with `cargo build -p alera-cli --locked`, 3 jobs, and the same one-line `black_box` insertion in `room_outline.rs` twice. During compilation the `alera` rustc command contained both `-C debuginfo=line-tables-only` and `-C incremental=<target>\debug\incremental`. A fresh minimal crate using only the generated project config also showed both settings for dev, while its release build showed neither line-tables-only debug information nor incremental compilation.

| Step | Wall time | CPU time | Logical target size after | Logical incremental size after |
| --- | ---: | ---: | ---: | ---: |
| First build | 402.7 s | 763.0 s | 3.71 GB | 1.42 GB |
| Small-change rebuild 1 | 32.2 s | 51.6 s | 4.86 GB | 2.56 GB |
| Small-change rebuild 2 | 17.3 s | 19.5 s | 4.82 GB | 2.52 GB |

The peak memory of the whole validation job was 5.60 GB. Logical sizes count each hardlink as a file; after the second rebuild, `du` counted 3.87 GB apparent and 3.88 GB allocated for the target, with 2.08 GB in `debug\incremental`. These timing runs used the same dev profile settings on the SSD, but they were made before the review decision restored the shared target layout. Wall times under concurrent use of the shared target lock were not measured because another Cargo build was still active.

Finished raw results of the first matrix are in `D:\c\bm\results.txt`. `D:\c\bm` holds only files of that measurement and can be deleted afterwards.
