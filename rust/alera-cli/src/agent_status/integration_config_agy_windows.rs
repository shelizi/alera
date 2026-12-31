use std::path::Path;

use alera_core::process_shell::powershell_single_quoted;
use base64::Engine as _;

pub(super) fn managed_command(script: &Path, event: &str) -> String {
    // AGY's Go runner escapes embedded double quotes as \" for cmd /c, which
    // cmd treats literally. Keep the command free of quotes and shell metacharacters
    // from profile paths. The script tag keeps managed-hook cleanup interoperable.
    let source = format!(
        "$env:ALERA_AGENT_TYPE='agy'; $env:ALERA_AGENT_HOOK_EVENT={}; & {}",
        powershell_single_quoted(event),
        powershell_single_quoted(&script.display().to_string()),
    );
    let bytes: Vec<u8> = source.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!(
        "set ALERA_MANAGED_HOOK=agent-hooks/alera-runtime-agent-hook.cmd&& powershell.exe -NoProfile -NonInteractive -EncodedCommand {encoded}"
    )
}
