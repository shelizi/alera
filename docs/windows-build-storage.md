# Local Windows Build Storage

Local Windows builds store compilation artifacts and caches at the root of a local fixed drive outside Dropbox. By default the preparer selects the ready fixed drive with the most available space, requiring at least 20 GB free. Prepare each checkout before running raw Flutter, Dart, Cargo, tests, code generation, or native-asset commands:

```powershell
& .\tool\development\prepare_windows_build_storage.ps1
pwsh -File tool/development/prepare_windows_build_storage.ps1 -CheckOnly
```

The standard Windows setup, `make` debug flows, `make rust-test`, Release build helper, and Final-Link exporter prepare storage automatically. Existing generated directories are moved without overwriting an existing destination. The preparation refuses a directory referenced by a running compiler or app and preserves a custom Cargo configuration instead of replacing it. Exact generated configurations written by previous versions are accepted once and migrated to the current form. Wait for the owning process to exit before retrying a migration.

| Contents | Physical storage |
| --- | --- |
| Native Cargokit | `<drive>:\c\n` |
| Bundled Rust CLI | `<drive>:\c\cli` |
| Direct Cargo, Rust tests, debug CLI | `<drive>:\c\t` |
| Flutter `build`, `.dart_tool`, Windows ephemeral files, preview/mobile/package caches, prebuilt libraries, local `.tools`, landing/edge dependencies and outputs | `<drive>:\alera-build\checkouts\<checkout-id>` |
| Pub, sccache, Zig/Gradle/npm/Bun caches, temporary files | `<drive>:\alera-build` |
| Isolated local release worktrees | `<drive>:\alera-build\worktrees` |

Flutter expects several generated paths inside its source checkout. Windows junctions keep those paths working while their contents reside on the selected drive. Each checkout has its own Flutter/CMake directories, while direct Cargo builds share `<drive>:\c\t` so dependency artifacts are reused; Cargo's target lock serializes concurrent access. The local `.cargo/config.toml` selects `<drive>:\c\t` and sets the Cargo dev profile to `debug = 'line-tables-only'` and `incremental = true`; the release profile is not changed. Preparation also exports `CARGO_PROFILE_DEV_DEBUG` and `CARGO_PROFILE_DEV_INCREMENTAL` so native Cargo builds launched outside the checkout see the same dev-only settings. It does not set `CARGO_INCREMENTAL`, because that variable overrides every profile. A user-level `CARGO_INCREMENTAL` or Cargo `build.incremental` setting still overrides the project profile; preparation warns when the variable is present and never edits the user-level Cargo configuration. `python3 tool/quality/incremental_build_guard.py` checks repository Cargo files, local `.cargo/config(.toml)`, and build scripts so debug/test incremental compilation is not accidentally turned off (explicit CI, migration, fixture, and benchmark exceptions live in `tool/quality/incremental_build_exceptions.json`). The selected roots are also written to the git-ignored `.cargo/alera-build-storage.json` so Dart debug tooling uses the exact same drive. The config is machine-local and git-ignored. Debug staging reads the configured Cargo target rather than assuming `rust/target`.

Generated paths beneath Dropbox also carry the Windows `com.dropbox.ignored` stream with value `1`. Preparation repairs missing attributes on existing junctions, and `-CheckOnly` rejects missing attributes. This is Dropbox's ignore mechanism; Git `.gitignore` does not control Dropbox syncing. If Flutter requires a physical generated directory inside the checkout, mark that directory before generating its contents with `Set-Content -LiteralPath '<generated-directory>' -Stream com.dropbox.ignored -Value 1`. Only mark generated output/cache directories, never the source checkout. See [Dropbox's ignored-file documentation](https://help.dropbox.com/sync/ignored-files).

The script exports build environment variables to the calling PowerShell process. When running raw commands, use `& .\tool\development\prepare_windows_build_storage.ps1` in the same PowerShell session so pub, sccache, Zig, and temporary files use the selected drive. To force a location, set `ALERA_BUILD_STORAGE_ROOT=X:\alera-build` and `ALERA_CARGOKIT_TEMP_DIR=X:\c`, or pass `-StorageRoot` / `-CargoScratchDirectory`. Starting preparation in a separate `pwsh` process creates the junctions/config but does not export environment variables back to its parent. Standard entry points prepare their own environment.

Incremental cache cleanup is manual. First list the caches:

```powershell
pwsh -File tool/development/clear_windows_cargo_incremental_caches.ps1
```

Inspect the listed paths, then rerun with `-Delete`. The script only removes `incremental` directories below the shared `<drive>:\c\t` Cargo target and leaves non-incremental artifacts in place. Do not run deletion while a Cargo build or test is active. No cleanup runs automatically during preparation.

`flutter clean` can remove generated directories and their junctions. Run preparation again before another build or test. Use Cargo's `clean --target-dir <exact-target>` to clear unused Rust artifacts, only after verifying no build uses that target. Do not delete a source worktree or its uncommitted files to clear compilation caches. The next build after cleaning must recompile the removed outputs.

The short `<drive>:\c\n` path protects Vulkan's nested CMake object paths from MSVC path limits. Keep Ninja and `GGML_CCACHE=OFF` for Windows native builds. Linux/macOS and GitHub Actions retain their existing paths; Windows CI continues to use its explicit `R:\c` configuration. This policy relocates Alera build outputs and per-build caches, not system-installed Visual Studio/Rustup or other projects' package stores.
