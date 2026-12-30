$ErrorActionPreference = 'Stop'
$revision = '0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239'
$files = @{
    'en-ru-uk.tzf.gz' = '5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53'
    'tinylid.bin.gz' = '40237963d6012b31ac8a62a3efe887f0a1a1a07ed6dd99bf0b3e48b739029876'
    'silero_vad.onnx.gz' = '4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13'
}
foreach ($file in $files.Keys) {
    $path = Join-Path $PSScriptRoot $file
    if (!(Test-Path $path)) {
        curl.exe -fsSL --retry 3 "https://huggingface.co/TelegramMessenger/TinyASR/resolve/$revision/models/$file" -o "$path.part"
        if ($LASTEXITCODE -or (Get-FileHash "$path.part").Hash -ne $files[$file]) { throw "Download failed: $file" }
        Move-Item "$path.part" $path
    }
    if ((Get-FileHash $path).Hash -ne $files[$file]) { throw "Checksum mismatch: $file" }
}
