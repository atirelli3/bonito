#!/usr/bin/env pwsh
# install.ps1 - installs the latest bonito release and the kuna it pins into
# $env:BONITO_INSTALL_DIR (default $HOME\.local\bin), each verified against its own release's
# sha256 sums. Run with -SelfTest to check the parsing logic without network access.
param(
    [switch]$SelfTest
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Repo = 'atirelli3/bonito'
$KunaRepo = 'Noelo-Lab/kuna'
$InstallDir = if ($env:BONITO_INSTALL_DIR) { $env:BONITO_INSTALL_DIR } else { Join-Path $HOME '.local\bin' }
# kuna ships no Windows-ARM build; bonito drives the x64 one under Windows' emulation there.
$KunaPlatform = 'windows-x86_64'

# Returns bonito's release-asset target triple for $Arch, or $null if unsupported.
function Get-BonitoTarget {
    param([string]$Arch)
    switch ($Arch) {
        'X64' { return 'x86_64-pc-windows-msvc' }
        'Arm64' { return 'aarch64-pc-windows-msvc' }
        default { return $null }
    }
}

# Returns @{ Sha; Asset; Version } parsed from one "SHA  kuna-vVERSION-PLATFORM.EXT" line of
# kuna.sha256, or $null if the line doesn't look like that.
function Get-KunaLineInfo {
    param([string]$Line)
    $Fields = $Line -split '\s+'
    if ($Fields.Length -lt 2) { return $null }
    $Match = [regex]::Match($Fields[1], '^kuna-v([0-9.]+)-.+$')
    if (-not $Match.Success) { return $null }
    return @{ Sha = $Fields[0]; Asset = $Fields[1]; Version = $Match.Groups[1].Value }
}

function Invoke-SelfTest {
    if ((Get-BonitoTarget X64) -ne 'x86_64-pc-windows-msvc') {
        throw 'selftest: Get-BonitoTarget X64 failed'
    }
    if ((Get-BonitoTarget Arm64) -ne 'aarch64-pc-windows-msvc') {
        throw 'selftest: Get-BonitoTarget Arm64 failed'
    }
    if ($null -ne (Get-BonitoTarget 'Mips')) {
        throw 'selftest: Get-BonitoTarget Mips should have failed'
    }

    $Line = 'cc9c8ac864e53d723c6f189739196c3a0ee84a3efa3714ab0886080699f16574  kuna-v1.1005-linux-arm64.tar.gz'
    $Info = Get-KunaLineInfo $Line
    if ($null -eq $Info `
            -or $Info.Sha -ne 'cc9c8ac864e53d723c6f189739196c3a0ee84a3efa3714ab0886080699f16574' `
            -or $Info.Asset -ne 'kuna-v1.1005-linux-arm64.tar.gz' `
            -or $Info.Version -ne '1.1005') {
        throw 'selftest: Get-KunaLineInfo failed'
    }

    'install.ps1: selftest ok'
}

if ($SelfTest) {
    Invoke-SelfTest
    exit 0
}

$Arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture
$Target = Get-BonitoTarget $Arch
if ($null -eq $Target) {
    [Console]::Error.WriteLine("install.ps1: unsupported architecture $Arch")
    exit 1
}

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
$Tmp = Join-Path ([System.IO.Path]::GetTempPath()) ([System.Guid]::NewGuid())
New-Item -ItemType Directory -Path $Tmp | Out-Null

try {
    $Asset = "bonito-$Target.zip"
    $ShaAsset = "bonito-$Target.sha256"
    $AssetPath = Join-Path $Tmp $Asset
    Invoke-WebRequest -Uri "https://github.com/$Repo/releases/latest/download/$Asset" -OutFile $AssetPath
    $ShaPath = Join-Path $Tmp $ShaAsset
    Invoke-WebRequest -Uri "https://github.com/$Repo/releases/latest/download/$ShaAsset" -OutFile $ShaPath
    $Expected = ((Get-Content $ShaPath) -split '\s+')[0]
    $Actual = (Get-FileHash $AssetPath -Algorithm SHA256).Hash.ToLower()
    if ($Actual -ne $Expected) {
        throw "install.ps1: $Asset does not match its sha256"
    }
    Expand-Archive -Path $AssetPath -DestinationPath $Tmp -Force
    Copy-Item (Join-Path $Tmp 'bonito.exe') (Join-Path $InstallDir 'bonito.exe') -Force
    "install.ps1: installed bonito -> $(Join-Path $InstallDir 'bonito.exe')"

    $KunaSumsPath = Join-Path $Tmp 'kuna.sha256'
    Invoke-WebRequest -Uri "https://github.com/$Repo/releases/latest/download/kuna.sha256" -OutFile $KunaSumsPath
    $KunaLine = Select-String -Path $KunaSumsPath -Pattern "-$([regex]::Escape($KunaPlatform))\." | Select-Object -First 1
    if ($null -eq $KunaLine) {
        throw "install.ps1: no kuna sum for $KunaPlatform in kuna.sha256"
    }
    $KunaInfo = Get-KunaLineInfo $KunaLine.Line
    if ($null -eq $KunaInfo) {
        throw "install.ps1: could not parse kuna.sha256 line: $($KunaLine.Line)"
    }

    $KunaExePath = Join-Path $InstallDir 'kuna.exe'
    $InstalledVersion = $null
    if (Test-Path $KunaExePath) {
        try {
            $InstalledVersion = ((& $KunaExePath --version 2>$null) | Out-String).Trim()
        } catch {
            $InstalledVersion = $null
        }
    }
    if ($InstalledVersion -eq "kuna $($KunaInfo.Version)") {
        "install.ps1: kuna $($KunaInfo.Version) already installed"
    } else {
        $KunaAssetPath = Join-Path $Tmp $KunaInfo.Asset
        Invoke-WebRequest -Uri "https://github.com/$KunaRepo/releases/download/v$($KunaInfo.Version)/$($KunaInfo.Asset)" -OutFile $KunaAssetPath
        $KunaActual = (Get-FileHash $KunaAssetPath -Algorithm SHA256).Hash.ToLower()
        if ($KunaActual -ne $KunaInfo.Sha) {
            throw "install.ps1: $($KunaInfo.Asset) does not match its pinned sha256"
        }
        $KunaExtractDir = Join-Path $Tmp 'kuna-extract'
        Expand-Archive -Path $KunaAssetPath -DestinationPath $KunaExtractDir -Force
        $KunaExe = Get-ChildItem -Path $KunaExtractDir -Filter 'kuna.exe' -Recurse | Select-Object -First 1
        Copy-Item $KunaExe.FullName $KunaExePath -Force
        "install.ps1: installed kuna $($KunaInfo.Version) -> $KunaExePath"
    }
} finally {
    Remove-Item -Recurse -Force $Tmp -ErrorAction SilentlyContinue
}

$PathDirs = $env:Path -split ';'
if ($PathDirs -notcontains $InstallDir) {
    ''
    "Add $InstallDir to your PATH:"
    "  `$env:Path = `"$InstallDir;`$env:Path`""
}
