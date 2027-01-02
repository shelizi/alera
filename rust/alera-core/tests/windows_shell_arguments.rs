//! What a program receives when it is started through `process_shell`. This
//! test is its own argument printer, so no Agent is started.

const PRINT: &str = "--print-arguments";

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.first().is_some_and(|first| first == PRINT) {
        for argument in &arguments[1..] {
            let hex: String = argument.bytes().map(|byte| format!("{byte:02x}")).collect();
            println!(":{hex}");
        }
        return;
    }
    #[cfg(windows)]
    windows::run();
}

#[cfg(windows)]
mod windows {
    use alera_core::process_shell::{unsafe_shell_argument, windowless_shell_command};

    use super::PRINT;

    const VALUES: &[&str] = &[
        "a\"b",
        "x\" & echo INJECTED & \"y",
        "a&b",
        "a|b",
        "%PATH%",
        "\"%PATH%\"",
        "50%",
        "%%",
        "!PATH!",
        "a^b",
        "<a>(b)",
        "ends with\\",
        "C:\\folder\\",
        "\\\"",
        "中文「引號」\"&\"",
    ];

    pub(super) fn run() {
        let folder = tempfile::tempdir().expect("folder");
        let program = std::env::current_exe().expect("test program");
        let program = program.to_string_lossy().into_owned();
        let batch = folder.path().join("print arguments.cmd");
        std::fs::write(&batch, format!("@echo off\r\n\"{program}\" {PRINT} %*\r\n"))
            .expect("batch file");
        let batch = batch.to_string_lossy().into_owned();

        for value in VALUES {
            let sent = vec![PRINT.to_owned(), (*value).to_owned(), "last".to_owned()];
            assert_eq!(printed(&program, &sent), [*value, "last"], "exe {value:?}");
            // The batch file adds the switch itself.
            assert_eq!(unsafe_shell_argument(&batch, &sent[1..], None), None);
            assert_eq!(
                printed(&batch, &sent[1..]),
                [*value, "last"],
                "batch {value:?}"
            );
        }

        let lines = vec![PRINT.to_owned(), "first\r\necho INJECTED\nlast".to_owned()];
        assert_eq!(printed(&program, &lines), [lines[1].as_str()]);
        assert!(unsafe_shell_argument(&batch, &lines[1..], None).is_some());
        assert!(windowless_shell_command(&batch, &lines[1..], None, None)
            .output()
            .is_err());

        // PowerShell reads the quotes again, so they are not handed to it.
        let forwarding = folder.path().join("forwarding.cmd");
        std::fs::write(&forwarding, "@powershell -File \"%~dp0a.ps1\" %*\r\n").expect("batch");
        let forwarding = forwarding.to_string_lossy().into_owned();
        let quoted = vec!["a\" --force \"b".to_owned()];
        assert!(unsafe_shell_argument(&forwarding, &quoted, None).is_some());
        assert_eq!(
            unsafe_shell_argument(&forwarding, &["plain words".to_owned()], None),
            None
        );
        println!("windows_shell_arguments: ok");
    }

    fn printed(executable: &str, arguments: &[String]) -> Vec<String> {
        let output = windowless_shell_command(executable, arguments, None, None)
            .output()
            .expect("the program starts");
        assert!(output.status.success(), "{output:?}");
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(|line| {
                let hex = line.strip_prefix(':').expect("only arguments are printed");
                let bytes = (0..hex.len())
                    .step_by(2)
                    .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("hex"))
                    .collect();
                String::from_utf8(bytes).expect("utf-8")
            })
            .collect()
    }
}
