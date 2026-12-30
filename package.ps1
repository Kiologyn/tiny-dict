$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    & "$PSScriptRoot\models.ps1"
    cargo build --locked --release
    if ($LASTEXITCODE) { throw 'Build failed' }
    $dir = 'dist\TinyDict'
    New-Item -ItemType Directory -Force $dir | Out-Null
    $items = @('target\release\tiny-dict.exe','en-ru-uk.tzf.gz','tinylid.bin.gz','silero_vad.onnx.gz','LICENSE','LICENSE-SILERO','NOTICE','README.md','README.ru.md')
    Copy-Item $items $dir -Force
    $licenses = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cannot list dependencies' }
    $notices = foreach ($pkg in $licenses.packages) {
        "$($pkg.name) $($pkg.version) | $($pkg.license) | $($pkg.repository)"
        Get-ChildItem (Split-Path $pkg.manifest_path) -File -Filter 'LICENSE*' | ForEach-Object { Get-Content -Raw -Encoding UTF8 $_.FullName }
    }
    $notices | Set-Content "$dir\ThirdParty.txt" -Encoding UTF8
    Set-Content "$dir\portable" -Value 'Store settings here'
    $names = @($items | ForEach-Object { Split-Path $_ -Leaf }) + @('ThirdParty.txt','portable')
    $paths = $names | ForEach-Object { Join-Path $dir $_ }
    Compress-Archive -Path $paths -DestinationPath 'dist\TinyDict-Portable-x64.zip' -Force
    $compiler = @("$env:LOCALAPPDATA\Programs\Inno Setup 7\ISCC.exe","${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe") | Where-Object {Test-Path $_} | Select-Object -First 1
    if (!$compiler) { $compiler = (Get-Command ISCC.exe).Source }
    & $compiler /Qp setup.iss
    if ($LASTEXITCODE) { throw 'Setup build failed' }
} finally { Pop-Location }
