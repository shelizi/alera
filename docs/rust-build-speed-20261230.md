# Rust Build Speed On Windows, Measured 2026-12-30

State: stopped before the end. No setting was changed yet, so the preparer, `AGENTS.md` and the Cargo profiles are as before.

One step at a time, 3 jobs, a few lines of `room_outline.rs` changed before each step. The output was on `D:`, which is a hard disk; `F:` is an SSD. Other builds ran at the same time, so compare CPU time and memory first. "Build" is `cargo build -p alera-cli`, "test" is one filtered test of the `alera` program.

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
- Incremental with line tables: CPU time falls by about 90% and memory does not rise. Worth keeping if old caches are removed, because the folder grows quickly.
- rust-lld: no clear difference. Do not adopt without more rounds.
- With incremental builds most of the time is no CPU work. The hard disk is the likely reason, but this was not checked. Measure the same on `F:`, which has only about 165 GB free.

Not measured: sccache, several checkouts sharing one output folder, and most of round 2.

## Continue

Work in `D:\alera-build\worktrees\rust-builds`, branch `perf/faster-rust-builds-20261229`. Finished steps are in `D:\c\bm\results.txt` and are skipped. Each step waits for 13 GB of free memory. The script changes one source line and restores it; after a hard stop restore it with `git checkout -- rust/alera-cli/src/terminal_host/server/room_outline.rs`.

```powershell
$env:SCCACHE_EXE = 'D:\c\bm\sccache.exe'
pwsh -NoProfile -File tool/development/rust_build_benchmark/run_rust_build_benchmark.ps1
```

Then change `prepare_windows_build_storage.ps1`: one output folder for each checkout instead of the shared `<drive>:\c\t`, line tables, incremental builds, and removal of old caches it made itself. It must accept the `.cargo/config.toml` text that it wrote before, or existing checkouts refuse to prepare. Release builds stay as they are. Update `AGENTS.md`, `docs/windows-build-storage.md` and `test_windows_build_storage.ps1` with it.

`D:\c\bm` holds only files of this measurement and can be deleted afterwards.
