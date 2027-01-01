use super::*;

#[test]
fn explicit_grok_home_wins_and_default_is_last_fallback() {
    let home = Path::new("fixture-home");
    let environment = BTreeMap::from([("GROK_HOME".into(), "custom/grok".into())]);

    assert_eq!(
        resolve_grok_home(None, &environment, home),
        Path::new("custom/grok")
    );
    assert_eq!(
        resolve_grok_home(None, &BTreeMap::new(), home),
        home.join(".grok")
    );
}

#[cfg(windows)]
#[test]
fn configured_path_and_scoop_shim_resolve_all_portable_homes() {
    let root = tempfile::tempdir().unwrap();
    let configured = portable_fixture(root.path(), "configured");
    let from_path = portable_fixture(root.path(), "from-path");
    let shims = root.path().join("shims");
    std::fs::create_dir_all(&shims).unwrap();
    std::fs::write(
        shims.join("grok.cmd"),
        format!("@\"{}\" %*\n", from_path.join("bin/grok.cmd").display()),
    )
    .unwrap();
    let environment = BTreeMap::from([
        ("PATH".into(), shims.to_string_lossy().into_owned()),
        ("PATHEXT".into(), ".COM;.EXE;.BAT;.CMD".into()),
    ]);

    assert_eq!(
        resolve_grok_home(
            Some(&configured.join("bin/grok.cmd")),
            &environment,
            root.path()
        ),
        configured.join("data/home/.grok")
    );
    let homes = resolve_grok_homes(
        Some(&configured.join("bin/grok.cmd")),
        &environment,
        root.path(),
    );
    assert!(homes.contains(&configured.join("data/home/.grok")));
    assert!(homes.contains(&from_path.join("data/home/.grok")));
    assert!(!homes.contains(&root.path().join(".grok")));
}

#[cfg(windows)]
#[test]
fn scoop_executable_path_resolves_without_a_shim() {
    let root = tempfile::tempdir().unwrap();
    let package = portable_fixture(root.path(), "direct");
    let environment = BTreeMap::new();

    assert_eq!(
        resolve_grok_home(Some(&package.join("grok.exe")), &environment, root.path()),
        package.join("data/home/.grok")
    );
}

#[cfg(windows)]
#[test]
fn configured_nonportable_launcher_wins_over_a_portable_path_launcher() {
    let root = tempfile::tempdir().unwrap();
    let configured = root.path().join("configured/grok.exe");
    std::fs::create_dir_all(configured.parent().unwrap()).unwrap();
    std::fs::write(&configured, b"fixture").unwrap();
    let portable = portable_fixture(root.path(), "path");
    let shims = root.path().join("shims");
    std::fs::create_dir_all(&shims).unwrap();
    std::fs::write(
        shims.join("grok.cmd"),
        format!("@\"{}\" %*\n", portable.join("bin/grok.cmd").display()),
    )
    .unwrap();
    let environment = BTreeMap::from([
        ("PATH".into(), shims.to_string_lossy().into_owned()),
        ("PATHEXT".into(), ".COM;.EXE;.BAT;.CMD".into()),
    ]);

    assert_eq!(
        resolve_grok_home(Some(&configured), &environment, root.path()),
        root.path().join(".grok")
    );
}

#[cfg(windows)]
#[test]
fn a_package_that_runs_the_updated_copy_is_still_portable() {
    let root = tempfile::tempdir().unwrap();
    let package = portable_fixture(root.path(), "updating");
    let wrapper = dunce::canonicalize(package.join("bin/grok.cmd")).unwrap();
    std::fs::write(
        &wrapper,
        concat!(
            "@echo off\n",
            "setlocal\n",
            "call \"%~dp0_grok-env.cmd\"\n",
            "set \"GROK_EXE=%GROK_PORTABLE_ROOT%\\grok.exe\"\n",
            "if exist \"%USERPROFILE%\\.grok\\bin\\grok.exe\" set \"GROK_EXE=%USERPROFILE%\\.grok\\bin\\grok.exe\"\n",
            "\"%GROK_EXE%\" %*\n",
            "exit /b %ERRORLEVEL%\n",
        ),
    )
    .unwrap();
    let environment = BTreeMap::from([(
        "PATH".to_string(),
        package.join("bin").display().to_string(),
    )]);

    let resolved = resolve_grok_home(Some(&wrapper), &environment, root.path());
    assert!(resolved.ends_with("data/home/.grok"));
    assert_ne!(resolved, root.path().join(".grok"));
}

#[cfg(windows)]
fn portable_fixture(root: &Path, name: &str) -> PathBuf {
    let package = root.join(name).join("scoop/apps/grok_portable/current");
    let bin = package.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(package.join("grok.exe"), b"fixture").unwrap();
    std::fs::write(
        bin.join("grok.cmd"),
        b"@echo off\nsetlocal\ncall \"%~dp0_grok-env.cmd\"\n\"%GROK_PORTABLE_ROOT%\\grok.exe\" %*\nexit /b %ERRORLEVEL%\n",
    )
    .unwrap();
    std::fs::write(
        bin.join("_grok-env.cmd"),
        concat!(
            "@echo off\n",
            "set \"GROK_PORTABLE_ROOT=%~dp0..\"\n",
            "for %%I in (\"%GROK_PORTABLE_ROOT%\") do set \"GROK_PORTABLE_ROOT=%%~fI\"\n",
            "set \"USERPROFILE=%GROK_PORTABLE_ROOT%\\data\\home\"\n",
            "set \"HOME=%GROK_PORTABLE_ROOT%\\data\\home\"\n",
            "set \"APPDATA=%GROK_PORTABLE_ROOT%\\data\\AppData\\Roaming\"\n",
            "set \"LOCALAPPDATA=%GROK_PORTABLE_ROOT%\\data\\AppData\\Local\"\n",
            "set \"GROK_BIN_DIR=%GROK_PORTABLE_ROOT%\"\n",
            "set \"GROK_HOME=%USERPROFILE%\\.grok\"\n",
        ),
    )
    .unwrap();
    package
}
