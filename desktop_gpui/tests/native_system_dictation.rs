//! Explicit Windows platform-recognizer conformance; no physical microphone.
#[cfg(windows)]
#[path = "../src/native_system_dictation.rs"]
mod native_system_dictation;

#[cfg(windows)]
#[test]
#[ignore = "requires installed zh-TW Windows speech recognizer and synthesis voice"]
fn windows_system_dictation_round_trip() {
    use std::{process::Command, sync::atomic::AtomicBool};
    let cancelled = AtomicBool::new(false);
    native_system_dictation::probe(Some("zh-TW"), &cancelled).unwrap();
    assert!(native_system_dictation::probe(Some("en-XX"), &cancelled).is_err());
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", r#"
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Speech
$s=New-Object System.Speech.Synthesis.SpeechSynthesizer
$m=New-Object IO.MemoryStream
try {
    $v=$s.GetInstalledVoices()|Where-Object {$_.Enabled -and $_.VoiceInfo.Culture.Name -eq 'zh-TW'}|Select-Object -First 1
    if (!$v) {throw 'Missing zh-TW voice'}
    $s.SelectVoice($v.VoiceInfo.Name)
    $format=New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000,[System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,[System.Speech.AudioFormat.AudioChannel]::Mono)
    $s.SetOutputToAudioStream($m,$format)
    $s.Speak(([string][char]0x4F60+[char]0x597D+[char]0x4E16+[char]0x754C))
    $s.SetOutputToNull()
    $bytes=$m.ToArray()
    [Console]::OpenStandardOutput().Write($bytes,0,$bytes.Length)
} finally {$s.Dispose();$m.Dispose()}
"#]).output().unwrap();
    assert!(output.status.success() && output.stdout.len() > 3200);
    assert_eq!(output.stdout.len() % 2, 0);
    let pcm: Vec<i16> = output.stdout.chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    let text = native_system_dictation::transcribe(Some("zh-TW"), pcm, 30, &cancelled).unwrap();
    assert!(!text.trim().is_empty());
    println!("Windows system recognizer returned {} characters", text.chars().count());
    cancelled.store(true, std::sync::atomic::Ordering::Release);
    assert_eq!(
        native_system_dictation::transcribe(Some("zh-TW"), vec![1; 3200], 30, &cancelled).unwrap_err().kind(),
        std::io::ErrorKind::Interrupted,
    );
}
