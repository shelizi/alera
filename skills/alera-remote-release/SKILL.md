---
name: alera-remote-release
description: Build and publish Alera Classic (Flutter) and Alera Native (GPUI) Windows x64 semi-compiled Final-Link Kits to the internal file server. Default Windows half-compiled publication to coordinated Classic + GPUI release, one pinned version and shared Runtime CLI in two independent edition directories inside one ZIP. Standalone entrypoints are for explicit single-edition maintenance. Use for Alera Windows Release, internal half-compiled/Final-Link publish or refresh, repeat releases, and remote Release verification. Run the one-command release entrypoint for routine publishing. Use home-node for the Alera workspace, protect uncommitted work, verify Release flavor and kit metadata, compare local/remote SHA-256 and ZIP integrity, and never git-push unless the user explicitly asks.
---

# Alera Remote Release

Use the project's tracked Windows Final-Link workflow to publish the reusable semi-compiled Release package. Treat successful upload as incomplete until Release identity, package contents, hash, and remote ZIP integrity are verified.

## Quick start: choose the requested desktop edition

Bootstrap home-node, select the Alera workspace, confirm the Git repository (often the alera child directory), and use local main. Default internal desktop half-compiled publishing to coordinated Classic + GPUI. Finish existing pending releases in their recorded mode before reserving a new version.

### Coordinated Classic + GPUI half-compiled release (default)

~~~powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tool/release/release_desktop_final_link.ps1
~~~

- Append -Plan for read-only preview. One version/build and release commit for both editions; existing exclusive Classic version allocator lock, exact prepared-ancestor recovery if main advances.
- Classic builds one validated local ZIP. GPUI verifies that archive and extracts its exact Runtime CLI instead of a second Cargo build. Frontend build targets remain independent; do not merge different Cargo feature graphs.
- Verify every edition entry hash and shared CLI identity. Publish one versioned Alera-Desktop-Final-Link-Kit-v<version>-build<build>-<12-char-commit>.zip with Classic/ and GPUI/ independent kit directories, existing BAT/CMD launchers, desktop-release.json and README.txt. Each edition keeps its required copy of the identical CLI binary.
- Retain local validated edition/bundle receipts. Retry the same version without rebuilding verified editions. Promote only the combined verified ZIP with hash-addressed staging and no-clobber rename. Require DESKTOP_PUBLICATION_OK, exact remote/container SHA-256, ZIP integrity and login/download HTTP 200/302. Use a managed operation with a fixed budget up to three hours and reattach to the same operation.
- Preserve legacy standalone archive names/layouts for explicit single-edition maintenance; do not replace Classic stable with the incompatible combined directory layout. No GitHub push/tag or forced service restart. Distinguish offline regression from real end-to-end build/publication.

### GPUI / Native half-compiled release

~~~powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tool/release/release_gpui_final_link.ps1
~~~

- Append -Plan for a read-only preview of the exact local main commit, version, archive name and presence of a validated local archive. It does not create a worktree, build, upload, or mutate Git.
- Use a unique managed operation_id derived from the GPUI source commit and a fixed process budget sufficient for a clean Rust build (up to three hours). Reattach to an existing operation; do not launch a concurrent publisher.
- GPUI version identity is gpui-<12-character source commit>; do not change Classic pubspec.yaml, release metadata, Git tags or mobile versions. The separate versioned archive is AleraNative-Final-Link-Kit-<12-character source commit>.zip, never Alera-Final-Link-Kit.zip.
- The tracked exporter captures actual MSVC linker inputs from Rust 1.98 Release, bundles the matching alera.exe CLI and finalizer, verifies per-file hashes, extracts the ZIP into a new directory and performs the final link. The transfer kit must not contain the final GPUI UI executable. It requires a compatible MSVC x64 linker/Windows SDK, not Cargo or Rust source at the destination.
- Require finalize.bat and finalize_with_portable_sdk.cmd in the ZIP root and hash manifest. The publisher must run portable CMD verification and a real BAT final link from an extracted archive. The launchers discover compatible Microsoft x64 linker/SDK automatically; portable overrides are ALERA_WINDOWS_SDK_ROOT, ALERA_WINDOWS_SDK_VERSION, and ALERA_NATIVE_LINKER. The CLI alera.exe remains intentionally bundled, but AleraNative.exe must be absent until final link.
- For an explicitly requested launcher-only correction of an existing GPUI archive, run tool/release/repair_native_link_kit.ps1 -SourceCommit <full SHA> -OriginalZip <retained local ZIP> -OriginalSha256 <original verified SHA>. Preserve the original, verify all unchanged compiled input hashes, and require successful BAT relinking before creating the repair receipt. Afterward use release_gpui_final_link.ps1 -SourceCommit <full SHA> -ReplaceArchiveSha256 <original verified SHA> only with the user's explicit request. The server must match the original digest or the new digest, or have no existing file; never replace unrelated bytes. Routine publication remains non-overwriting.
- The validated.json receipt in the ignored .worktrees/gpui-final-link-releases/<commit>/ directory is written only after actual archive relinking. A subsequent run for the same source automatically reuses and verifies the exact local archive. If main advanced, pass -SourceCommit <full original commit SHA> only to resume a previously validated ancestor archive. Do not edit or invent receipts. If the previous job predates this entrypoint, reattach to the original operation and verify its actual ZIP rather than rebuilding under a new path.
- Upload to the separate versioned Native file name via staged hash and ZIP verification with atomic non-overwriting promotion. Never overwrite a differing existing version, restart Docker, or alter Classic. Success requires terminal exit 0, NATIVE_PUBLICATION_OK, local/remote/container SHA-256 agreement, ZIP integrity, login HTTP 200 and protected download HTTP 302.
- If transfer fails after validation, retry the same source with its receipt; retain artifacts and logs for diagnosis. If the linker fails before validation, diagnose it and retry using a new isolated attempt. Do not publish an ordinary complete Native executable ZIP as a half-compiled kit.
- Report GUI smoke/older MSVC compatibility or authenticated HTTP download as unverified unless actually tested. Do not imply a public Native release or Classic update.

### Classic (Flutter) half-compiled release

For an explicitly requested standalone Classic release or an existing Classic-only pending release, run **one command** from local main:

~~~powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tool/release/release_windows_final_link.ps1
~~~

Do not manually bump versions, edit metadata, construct a ZIP, or invoke the low-level publisher for routine requests. The entrypoint validates the Git state, advances desktop patch/build, commits only the two release metadata files, pins the source, calls the authoritative publisher, and reports the verified result. It preserves mobile metadata and unrelated work. It does not fetch, merge, push, create a tag, or trigger GitHub CI.

- Prefer an authorized managed command with a fixed one-hour process deadline and a unique operation_id per requested release; poll/reattach the same operation. Do not spawn a new process just because the response wait times out.
- A running job is not a completed release. Report completion only after exit 0 and the publisher's ZIP/hash/container checks. If the retained operation is lost, verify the served manifest and SHA-256 against the expected release before reporting success.
- After a failed/interrupted run, diagnose the actual error, then rerun the same command to resume its pending version when main still matches. The pending record and validated promotion receipt are stored in the Git common directory, not tracked files. If the receipt exists, verify the already published archive (exact version, commit, SHA-256, ZIP and service HTTP checks); do not rebuild or upload again.
- For a legacy pending release without a receipt, or when main advanced after promotion, recover only after independently obtaining the original validated local archive SHA-256 (retained build artifact or successful local validation log). Run the same entrypoint with -RecoverPublishedSha256 <64-hex-digest>. It identifies the exact pending release commit in main history, verifies the existing remote archive and live service, and clears pending only on success. Never use a hash taken solely from the remote package as evidence of its local build identity. Do not reset, discard the pending record, or republish stale source automatically.
- Do not restart a healthy file-server for a routine package update. The mounted uploads directory makes the atomic file replacement visible to the running server. Verify the container hash, login HTTP 200, and protected download HTTP 302. If the existing container is exited or created, attempt a bounded start once and verify again; do not force restart, recreate containers, or restart Docker. A running but unhealthy service or hash mismatch is a failed publication verification, not permission to disrupt unrelated services.
- Optional read-only preview: append -Plan. This does not bump, commit, build, upload, or contact GitHub.
- The existing tool/release/publish_windows_final_link.ps1 is the low-level publisher, not the default entrypoint. It handles isolated worktrees, Release checks, staged rsync, atomic promotion, validated promotion receipts, and container-visible SHA-256 plus non-disruptive HTTP checks; the new entrypoint additionally requests exact commit/version and stable-version protection.
- For an explicitly requested GitHub push/full release, follow the separate Git identity gate below. Do not treat internal half-compiled publication alone as permission to push tags.

## Classic diagnostic/reference workflow

1. Connect to the Alera workspace with `home-node`.
   - Follow the connector's bootstrap requirement before project operations.
   - Resolve the current Alera workspace/repository instead of hardcoding a workspace ID.
   - The repository may be nested below the selected workspace; confirm with Git before running commands.

2. Inspect Git state before building.
   - Confirm the local branch and local `main` HEAD.
   - Run `git status --short --branch` and record ahead/behind state relative to `origin/main` when available.
   - Interpret an unqualified request for `main` as the current **local `main`**, not `origin/main`.
   - Do not pull, fetch/rebase, merge, or push unless the user explicitly requests it.
   - Do not include uncommitted tracked changes in a `main` release. If tracked changes are present, build from an isolated clean worktree at local `main` HEAD instead of stashing or overwriting the user's work.
   - Known harmless local history may remain under `docs/history-session/`.
   - `tool/release/build_windows_release.ps1` is a local incremental Release-build helper, not the publishing authority for this workflow. Do not substitute it for the tracked Final-Link exporter below.

### Version preparation implemented by the one-command entrypoint (diagnostic reference)

- For a fresh internal Windows Final-Link publication, the entrypoint advances the desktop version. A pending retry reuses the same version and commit.
- Read the current `pubspec.yaml` version in `major.minor.patch+build` form.
- Default bump rule: take the maximum known desktop semantic version and build number independently from local main, cached fork/main (when present), and the highest local stable desktop tag within that major/minor release family; ignore unrelated upstream tag series, then increment `patch` by 1 and increment `build` by 1. Example: `0.82.1+258` -> `0.82.2+259`.
- Update `tool/release/prepared_release.json` in the same change:
  - `sourceSha` = the local `main` HEAD before the version-bump commit;
  - `desktop.artifactVersion` and `desktop.releaseVersion` = the new semantic version;
  - `desktop.buildNumber` = the new build number;
  - `desktop.tag` = `v<new version>`;
  - `desktop.previousTag` = the newest prior `release: vX.Y.Z` commit reachable on the release source's **first-parent** history (not necessarily the immediately preceding version number when parallel histories were merged);
  - leave mobile fields unchanged unless the user explicitly requests a mobile release.
- Commit only these release metadata changes as `release: v<new version>` before running the Final-Link publisher.
- Use the resulting release commit as the intended local `main` HEAD for package identity checks and publication.
- Never republish the same desktop version as the current stable package unless the user explicitly asks for a rebuild of an existing version. Prefer verify-only recovery of a validated existing publication.

3. Build/export with the tracked Final-Link exporter.

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tool/windows-finalizer/export_final_link_kit.ps1 -Force
```

   - This is the authoritative workflow. It performs the Windows Release build, generates `CHANGELOG.md` from the prior release commit through the pinned source commit, and creates `build/final-link-kit/Alera-Final-Link-Kit.zip`. The package root changelog must identify the exact version and source commit.
   - Do not replace it with a hand-written ZIP or with `tool/release/build_windows_release.ps1`.
   - A Flutter progress line mentioning `alera-dev.exe` is **not evidence by itself** that the package is a dev build. The project defines a dev default name before `ALERA_FLAVOR=release` selects the production identity. Determine flavor only from the generated Release project, manifest, and AOT payload checks below.
   - Classify command output by terminal result, not by stream name or wording alone:
     - **Fatal failure**: non-zero process exit code, explicit exporter exception/termination, missing required artifact, hash mismatch, invalid ZIP, or failed Release identity check. Stop and do not publish.
     - **Non-fatal diagnostic**: text written to stderr while the parent command still exits 0 and every required artifact/Release check passes. Report it only when materially useful; do not call the build failed.
     - **Warning**: lines explicitly marked `warning` (including Rust/MSBuild warnings). Do not label these as errors unless they cause a non-zero exit or a required verification failure.
   - Do not decide success while the build is still running. Wait for the terminal exit code, then validate the newly generated artifacts.
   - If the build command has a fatal failure, stop. Never upload a previous/stale package after a failed build.

### Windows toolchain failure triage

Before retrying a failed Windows build, classify the failure. Do not repeatedly reinstall, relocate, or swap compilers when the evidence already shows the compiler is being invoked.

- If `cl.exe` is found/invoked and MSBuild fails with `MSB4018`, `Microsoft.Build.Utilities.FileTracker`, `InitializeCommonApplicationDataPaths`, and `System.ArgumentException` / an illegal path-format error, treat this as a **host .NET Framework/MSBuild FileTracker failure**, not a missing C++ compiler.
- Probe the failing runtime with **Windows PowerShell 5.1**, not only PowerShell 7. `pwsh` can report a valid `CommonApplicationData` while .NET Framework still returns an empty string or throws.
- If Windows PowerShell 5.1 reports empty/broken `CommonApplicationData` while `C:\ProgramData` exists and HKLM `Common AppData` points to `C:\ProgramData`, stop retrying environment-variable patches or different Visual Studio generators. The shell-folder resolution itself is broken for the .NET Framework runtime used by MSBuild.
- Do not spend additional retries on `TrackFileAccess=false` or `MinimalRebuildFromTracking=false` after this signature is confirmed. `CL` and `GetOutOfDateItems` can initialize `FileTracker` even with tracking disabled.
- Do not assume changing from an extended `\\?\...` working directory to a normal drive path fixes this signature. Verify the Windows PowerShell 5.1 folder probe instead.
- Flutter's Windows build path uses a Visual Studio generator; do not expect a CMake/Ninja environment variable alone to make `flutter build windows` bypass MSBuild.
- When Visual Studio is installed on a secondary drive, search likely VS/SDK roots first instead of recursively scanning the entire drive. Prefer the complete VS2022 x64 toolchain when available, and use the exact CMake generator instance syntax `path,version=<installationVersion>` when CMake does not discover it from the registry.
- If the FileTracker signature is proven, follow `references/windows-msbuild-recovery.md` rather than repeating the normal exporter build. Keep the normal exporter as the publishing authority and preserve every Release/package verification below.

4. Verify the package is genuinely Release before upload.
   - Confirm `build/windows/x64/runner/Alera.vcxproj` exists.
   - In its `Release|x64` configuration confirm:
     - `TargetName` is `Alera`.
     - compiler definitions contain `NDEBUG`.
     - `ALERA_APP_NAME=L"Alera"`.
     - `ALERA_APP_ID=L"dev.leynier.alera"`.
   - Confirm the newly generated `build/windows/x64/runner/Release/data/app.so` belongs to this build.
   - Read `build/final-link-kit/Alera-Final-Link-Kit/kit-manifest.json` and confirm:
     - `product` is `Alera`.
     - `sourceCommit` equals the intended local `main` HEAD.
     - `outputExecutable` is `Alera.exe`.
     - Release compiler definitions include `NDEBUG`, `ALERA_APP_NAME=L"Alera"`, and `ALERA_APP_ID=L"dev.leynier.alera"`.
   - Inspect the ZIP and confirm:
     - root `CHANGELOG.md` displays the exact version/build number and source commit from `kit-manifest.json`; its SHA-256 entry is correct in `sha256sums.json`;
     - exactly one `payload/data/app.so` exists;
     - the runtime sidecar `payload/resources/alera/alera.exe` exists;
     - the build-machine final runner `Alera.exe` is not included in the transferable payload.
   - Compute the local SHA-256 and record it.
   - See `references/verification-commands.md` for command templates.

5. Upload to the internal file server only after all local checks pass.
   - Use the deployment settings loaded by tool/release/local_publish_config.ps1. Copy the inert local_publish_config.example.json to the repository-root .alera-release.local.json (ignored), or use the ALERA_RELEASE_* process environment variables. Never track deployment values or credentials.
   - Stable destination:
     `<configured-remote-directory>/Alera-Final-Link-Kit.zip`
   - Prefer `rsync` over SCP for repeat releases. The tracked publisher auto-detects local rsync and supports `-RsyncPath`; `-UploadTransport rsync` can require it explicitly, while `auto` falls back to SCP only when local rsync is unavailable.
   - Keep rsync delta/resume behavior together with atomic replacement:
     1. sync to `<configured-remote-directory>/.Alera-Final-Link-Kit.uploading.zip`;
     2. when staging does not exist but the stable package does, seed staging from stable first so rsync has a delta basis; if an interrupted staging file already exists, preserve it so rsync can resume/update it;
     3. use `--partial --inplace --no-whole-file` and do not promote until validation succeeds;
     4. compute staging SHA-256 and run `unzip -t`;
     5. only when both pass and the hash equals the local hash, rename it to the stable destination with `mv -f`;
     6. verify the stable destination again.
   - Do not update the legacy `Alera-Final-Link-Kit-EWDK-Aware.zip` unless the user explicitly asks. The current standard kit already contains the portable-SDK finalizer workflow.

6. Verify remote state.
   - Treat SSH/rsync/SCP diagnostics with the same classification rule: stderr text alone is not failure. Use the command exit code plus hash/ZIP assertions.
   - Remote SHA-256 must exactly equal the local SHA-256.
   - Remote `unzip -t` must succeed and print/return an explicit success marker such as `ZIP_OK`.
   - Use direct remote paths in SSH verification commands. Avoid `$f`-style remote shell variables from a Windows caller because quoting/interpolation mistakes can make verification target the wrong path.
   - If upload or verification fails, do not claim completion. Preserve/report the failure and do not replace the stable file unless the staged artifact has passed verification.

7. Confirm the working tree after publishing.
   - Run `git status --short --branch` again.
   - Confirm the build/upload process did not add tracked modifications.
   - Leave pre-existing untracked files untouched.

## Git tag / commit identity gate (only for explicitly requested GitHub releases)

Only when the user explicitly requests GitHub release/tag publication, create and push an **annotated** Git tag `vX.Y.Z` whose peeled commit is the exact release source commit recorded by `kit-manifest.json` and the ZIP's root `CHANGELOG.md`.

1. Before publication, fetch `fork/main` and inspect remote `main` plus all `refs/tags/vX.Y.Z` values. Never overwrite or move an existing version tag. When local `main` and remote `main` diverge, integrate on a clean separate worktree and preserve the user's dirty `main`. Push the release commit to `fork/main` only after verifying it descends from the latest remote `main` and release metadata matches the intended commit.
2. Keep `pubspec.yaml` version/build, `prepared_release.json` desktop version/build/tag, and the upcoming release commit synchronized. Verify `prepared_release.json.sourceSha` is the release commit's **first parent** and the previous release marker is reachable on its first-parent history. Commit these metadata changes as `release: vX.Y.Z` (other audited Skill changes can be committed separately before that release commit).
3. Build and publish via the tracked Final-Link wrapper from an isolated pinned worktree (`-AllowNonMain` is valid only for a reviewed clean release branch whose HEAD has already been pushed as `fork/main`). Do not tag on a failed build, partial upload, missing artifact, failed SHA-256 comparison, or failed remote ZIP integrity check.
4. After **successful** publication, verify: `git ls-remote fork refs/heads/main` equals the expected commit; `kit-manifest.json.sourceCommit` and the ZIP `CHANGELOG.md` source commit match that commit; then `git tag -a vX.Y.Z <sha> -m "Alera vX.Y.Z Final-Link Release"` and `git push fork refs/tags/vX.Y.Z`. Reject pre-existing different local/remote tags; never use `--force`.
5. Verify the remote tag with `git ls-remote fork refs/tags/vX.Y.Z^{}` (for annotated tag) and compare to remote `main`, manifest, and changelog. A tag may trigger a full GitHub Actions release. Never push a tag for a half-compiled-only request; a GitHub Release object is not implied by an internal upload.
6. Report the release version and build, final commit, remote branch and tag peeled SHA, ZIP SHA-256, remote `ZIP_OK`, and excluded dirty files. Never claim publication, tag creation, or remote upload before verifying the actual result.

### Minimum repeatable tag-verification commands

```powershell
$expected = (git rev-parse HEAD).Trim()
$branchSha = ((git ls-remote fork refs/heads/main) -split '\s+')[0]
if ($branchSha -ne $expected) { throw 'Remote main does not match release commit' }
$tag = 'vX.Y.Z' # replace with prepared_release.json desktop.tag
$existing = @(git ls-remote fork "refs/tags/$tag" "refs/tags/$tag^{}")
if ($existing.Count -gt 0) { throw "Tag already exists: $tag" }
git tag -a $tag $expected -m "Alera $tag Final-Link Release"
git push fork "refs/tags/$tag"
$peeled = ((git ls-remote fork "refs/tags/$tag^{}") -split '\s+')[0]
if ($peeled -ne $expected) { throw 'Tag does not point at published commit' }
```

## Reporting

Keep the completion report concise and include:

- local `main` commit used;
- confirmation that Release identity checks passed;
- fatal failures separately from non-fatal diagnostics/warnings; never summarize successful warning-only output as a script error;
- package filename and stable remote destination;
- local and remote SHA-256 match;
- remote ZIP integrity result;
- any pre-existing uncommitted files that were excluded;
- explicit note that no Git push occurred unless the user requested one.

Do not expose internal server IP addresses, credentials, or key paths.
