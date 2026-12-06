# Fixed Windows System.Speech worker. Only locale/mode are environment inputs.
# The recording is PCM on stdin; the reviewed transcript is UTF-8 on stdout.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object Text.UTF8Encoding($false)
$engine = $null
$memory = $null
try {
    Add-Type -AssemblyName System.Speech
    $locale = $env:ALERA_SYSTEM_SPEECH_LOCALE
    if ($locale) {
        $locale = $locale.Replace('_','-')
        if ($locale -eq 'zh-Hant-TW') { $locale = 'zh-TW' }
        if ($locale -eq 'zh-Hans-CN') { $locale = 'zh-CN' }
        $selected = [System.Speech.Recognition.SpeechRecognitionEngine]::InstalledRecognizers() |
            Where-Object { $_.Culture.Name -eq $locale } | Select-Object -First 1
        if (!$selected) { exit 2 }
        $engine = New-Object System.Speech.Recognition.SpeechRecognitionEngine($selected.Id)
    } else {
        $engine = New-Object System.Speech.Recognition.SpeechRecognitionEngine
    }
    $engine.LoadGrammar((New-Object System.Speech.Recognition.DictationGrammar))
    if ($env:ALERA_SYSTEM_SPEECH_MODE -eq 'probe') {
        [Console]::Write('OK')
        exit 0
    }
    $memory = New-Object IO.MemoryStream
    [Console]::OpenStandardInput().CopyTo($memory)
    if ($memory.Length -eq 0 -or $memory.Length -gt 3840000 -or $memory.Length % 2 -ne 0) { exit 1 }
    $memory.Position = 0
    $format = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000,[System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,[System.Speech.AudioFormat.AudioChannel]::Mono)
    $engine.SetInputToAudioStream($memory,$format)
    Register-ObjectEvent -InputObject $engine -EventName SpeechRecognized -SourceIdentifier alera-recognized | Out-Null
    Register-ObjectEvent -InputObject $engine -EventName RecognizeCompleted -SourceIdentifier alera-completed | Out-Null
    $engine.RecognizeAsync([System.Speech.Recognition.RecognizeMode]::Multiple)
    $texts = New-Object 'System.Collections.Generic.List[string]'
    while ($true) {
        $event = Wait-Event -Timeout 1
        if ($null -eq $event) { continue }
        Remove-Event -EventIdentifier $event.EventIdentifier
        if ($event.SourceIdentifier -eq 'alera-completed') {
            if ($event.SourceEventArgs.Error -or $event.SourceEventArgs.Cancelled) { exit 1 }
            break
        }
        if ($event.SourceIdentifier -eq 'alera-recognized') {
            $texts.Add($event.SourceEventArgs.Result.Text)
        }
    }
    $text = ($texts -join ' ').Trim()
    if (!$text) { exit 3 }
    if ([Text.Encoding]::UTF8.GetByteCount($text) -gt 65536) { exit 1 }
    [Console]::Write($text)
} catch {
    exit 1
} finally {
    Unregister-Event -SourceIdentifier alera-recognized -ErrorAction SilentlyContinue
    Unregister-Event -SourceIdentifier alera-completed -ErrorAction SilentlyContinue
    if ($engine) { $engine.Dispose() }
    if ($memory) { $memory.Dispose() }
}
