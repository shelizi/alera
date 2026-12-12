# Windows Classic keyboard repair

Two independent failures were reproduced on Windows: Flutter's stale key
state after an IME ProcessKey transition, and a duplicate initial ConPTY
cursor-position response that can consume ordinary input during shell startup.

The Windows Classic build uses the official Flutter framework and engine
revision in `tool/release/windows_classic_flutter_revision.txt` until a
validated stable SDK contains the upstream keyboard fix (Flutter PR #192105).
Do not copy a newer flutter_windows.dll into an older Flutter SDK or app
bundle: framework, Dart SDK and engine must be built together.

The shared CI action selects the exact revision on Windows only. The local
Windows Release script rejects mismatched SDKs and sets the corresponding
prebuilt engine revision for the build. Example, from a checkout with the
pinned Flutter SDK available:

```powershell
pwsh -File tool/release/build_windows_release.ps1 -FlutterPath C:\sdk\flutter\bin\flutter.bat
```

Replace the example path with the pinned SDK's actual installation path.
The other platforms retain their existing stable SDK. Update the Windows
pin only after confirming the upstream fix and repeating native input
acceptance. A merged source change is not a published release.

The Host consumes the first ConPTY cursor query only when its response is
admitted to the input queue; on definitive rejection the original bytes
remain in the output stream. Later cursor queries pass through unchanged.
Accepted responses with uncertain delivery are not replayed.

Validation on the isolated Windows Debug candidate: native old/fixed keyboard
replay 0/27 versus 27/27, cold PowerShell input 0/3 versus 3/3, three shared
detach/return cycles preserving the same session, nine Rust matcher unit
tests, nine native matcher/admission trials, and normal process exit. The
forced-rejection native probe models one attached renderer; an unavailable
or permanently congested downstream is not guaranteed to respond.
