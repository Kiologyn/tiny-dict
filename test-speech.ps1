$ErrorActionPreference = 'Stop'
& "$PSScriptRoot\models.ps1"
Add-Type -AssemblyName System.Speech
function Render-Sample($culture, $text, $filename) {
    $voice = New-Object System.Speech.Synthesis.SpeechSynthesizer
    $format = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000,16,1)
    $stream = [IO.File]::Create((Join-Path $PSScriptRoot $filename))
    try {
        $voice.SelectVoiceByHints([System.Speech.Synthesis.VoiceGender]::NotSet,[System.Speech.Synthesis.VoiceAge]::NotSet,0,[cultureinfo]$culture)
        $voice.SetOutputToAudioStream($stream,$format)
        $voice.Speak($text)
    } finally { $voice.Dispose(); $stream.Dispose() }
}
Render-Sample 'en-US' 'Hello and welcome to the test of speech recognition on this computer.' 'test.raw'
Render-Sample 'ru-RU' 'Привет, сегодня мы проверяем распознавание русской речи на компьютере.' 'russian.raw'
cargo test --locked --release -- --include-ignored --nocapture
if ($LASTEXITCODE) { throw 'Tests failed' }
