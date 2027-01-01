# Isolated Desktop Testing

Windows only. Every hand or screen test of a desktop build starts through `tool/testing/start_isolated_desktop.ps1`, so that the test never reads the user's logins, writes their agent settings or starts a real Agent.

## What It Needs

- A debug Host built with `cargo build -p alera-cli --features isolated-host-conformance`, placed where the app takes its Host from: `alera.exe` beside a GPUI app, `resources\alera\alera.exe` of a Classic app. A release Host cannot be isolated: it keeps the account login in the login store of Windows, which no folder or variable replaces. The script refuses any other Host.
- For Classic, an app built with its own test app ID and `ALERA_E2E_SUPPORT_DIR`, given again as `-ClassicSupportDir`.
- A `-RunsRoot` folder for the test data. The script refuses one that is the user's home folder, holds it, or lies in a folder of an Agent there, also through a junction.

## What It Does

It removes every variable of Alera, of the Agent programs and of logins (`*_API_KEY`, `*_TOKEN` and the like), removes the folders of real Agents from `PATH`, and points `ALERA_TEST_HOME`, `USERPROFILE`, `HOME`, `APPDATA`, `LOCALAPPDATA`, the runtime folder and the GPUI state folder into the run folder. It never stops a program: close the test window yourself.

```powershell
pwsh -File tool/testing/start_isolated_desktop.ps1 -App gpui -Executable F:\build\gpui\alera-gpui-desktop.exe -RunsRoot F:\test-runs
```

`-CheckOnly` runs the checks and starts nothing. `-RelaunchOf <run>\gpui\launch.json` opens the same test data again. The app holds the output of the script open, so start the script with its output redirected when a tool waits for it to return.

Windows itself still answers with the real home folder for the app's own lookups, so the app's own settings outside the Host are only separated for the builds above. A test that needs an Agent uses a fake one from a profile with its full path.
