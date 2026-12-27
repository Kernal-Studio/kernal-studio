# Builds Kernal Studio and packs it into
# target\package\kernal-studio-<version>-windows-x86_64.zip.
#
#   packaging\windows\package.ps1 [-Docs DIR]
#
# -Docs: folder of documentation packs (.ksdoc) to include. Without it, they can
# be downloaded from the Settings of the IDE.
#
# Needs Rust and Python.
param([string]$Docs = "")

$ErrorActionPreference = "Stop"
$root = Resolve-Path "$PSScriptRoot\..\.."
if ($Docs) { $Docs = Resolve-Path $Docs }
Push-Location $root
try {
    cargo build --release --locked -p c64-ide --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) { throw "The build failed." }
    $version = ((cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json).packages |
        Where-Object name -eq "c64-ide").version

    $name = "kernal-studio-$version-windows-x86_64"
    $package = "target\package"
    $dir = "$package\$name"
    if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
    New-Item -ItemType Directory -Force $dir | Out-Null
    Copy-Item "target\x86_64-pc-windows-msvc\release\c64-ide.exe" "$dir\kernal-studio.exe"
    Copy-Item "README.md", "LICENSE.md", "c64.example.toml" $dir
    Copy-Item -Recurse "assets\licenses" "$dir\licenses"
    python packaging\notices.py --target x86_64-pc-windows-msvc "$dir\licenses"
    if ($LASTEXITCODE -ne 0) { throw "The licences of the crates are not complete." }
    if ($Docs) {
        New-Item -ItemType Directory "$dir\doc" | Out-Null
        Copy-Item "$Docs\*.ksdoc" "$dir\doc"
    }
    Compress-Archive -Force -Path $dir -DestinationPath "$package\$name.zip"
    Write-Output "Package: $package\$name.zip"
}
finally {
    Pop-Location
}
