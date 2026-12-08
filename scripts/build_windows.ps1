param(
    [string]$Target = "x86_64-pc-windows-msvc"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RepoDir = (Resolve-Path (Join-Path $ScriptDir "..")).Path
$ReleaseDir = Join-Path $RepoDir "release"
$Stamp = Get-Date -Format "yyyyMMdd_HHmmss"
$StagingDir = Join-Path $RepoDir ("release_staging_" + $Stamp)
$PackageName = "DarioTiGang-win-x64"
$ZipRoot = Join-Path $StagingDir "zip_root"
$PackageDir = Join-Path $ZipRoot $PackageName
$ZipPath = Join-Path $ReleaseDir ($PackageName + ".zip")

$AppExeName = (@((-join [char[]]@(0x8FBE,0x91CC,0x5965,0x63D0,0x809B,0x5C0F,0x52A9,0x624B)), '.exe') -join '')
$ReadmeName = (@((-join [char[]]@(0x9996,0x6B21,0x6253,0x5F00,0x8BF4,0x660E)), '.txt') -join '')

$CargoHomeDir = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE ".cargo" }
$RustupHomeDir = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE ".rustup" }

# Remap all local filesystem paths so zero username or host paths leak into the binary.
$RemapFlags = @(
    "--remap-path-prefix=C:\Users=/build",
    ("--remap-path-prefix=" + $env:USERPROFILE + "=/build"),
    ("--remap-path-prefix=" + $CargoHomeDir + "=/cargo"),
    ("--remap-path-prefix=" + $RustupHomeDir + "=/rustup"),
    ("--remap-path-prefix=" + $RepoDir + "=/src")
) -join " "

if ($env:RUSTFLAGS) {
    $env:RUSTFLAGS = "$RemapFlags $($env:RUSTFLAGS)"
} else {
    $env:RUSTFLAGS = $RemapFlags
}

Push-Location $RepoDir
try {
    Write-Host "==> Checking Rust target $Target..."
    $installed = (& rustup target list --installed) -split "`r?`n"
    if (-not ($installed -contains $Target)) {
        throw "Rust target $Target is not installed. Run: rustup target add $Target"
    }

    Write-Host "==> Building release binary for $Target..."
    & cargo build --release --target $Target
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE"
    }

    $BuiltExe = Join-Path $RepoDir ("target\$Target\release\dario-tigang.exe")
    if (-not (Test-Path -LiteralPath $BuiltExe)) {
        throw "Compiled executable not found: $BuiltExe"
    }

    Write-Host "==> Staging Windows release package in $PackageDir..."
    New-Item -ItemType Directory -Force -Path $PackageDir | Out-Null
    New-Item -ItemType Directory -Force -Path $ReleaseDir | Out-Null

    $StagedExe = Join-Path $PackageDir $AppExeName
    Copy-Item -LiteralPath $BuiltExe -Destination $StagedExe -Force

    $ReadmeLines = @(
    (@((-join [char[]]@(0x8FBE,0x91CC,0x5965,0x63D0,0x809B,0x5C0F,0x52A9,0x624B,0xFF08)), 'DarioTiGang', (-join [char[]]@(0xFF09)), 'Windows ', (-join [char[]]@(0x7248,0xFF08)), 'x64', (-join [char[]]@(0xFF0C)), 'Windows 10/11', (-join [char[]]@(0xFF09,0x9996,0x6B21,0x6253,0x5F00,0x8BF4,0x660E))) -join '')
    ''
    (@('1. ', (-join [char[]]@(0x8FD0,0x884C,0x65B9,0x6CD5))) -join '')
    (@('   ', (-join [char[]]@(0x89E3,0x538B,0x540E,0x53CC,0x51FB,0x300C,0x8FBE,0x91CC,0x5965,0x63D0,0x809B,0x5C0F,0x52A9,0x624B)), '.exe', (-join [char[]]@(0x300D,0x5373,0x53EF,0x542F,0x52A8,0xFF0C,0x65E0,0x9700,0x5B89,0x88C5,0x3002,0x56FE,0x6807,0x4F1A,0x51FA,0x73B0,0x5728,0x53F3,0x4E0B,0x89D2,0x7CFB,0x7EDF,0x6258,0x76D8,0xFF08,0x82E5,0x88AB,0x6298,0x53E0,0xFF0C,0x8BF7,0x70B9,0x51FB,0x4EFB,0x52A1,0x680F,0x53F3,0x4FA7,0x5411,0x4E0A,0x7BAD,0x5934,0x300C)), '^', (-join [char[]]@(0x300D,0x5E76,0x5C06,0x5176,0x62D6,0x5230,0x4EFB,0x52A1,0x680F,0x5E38,0x9A7B,0xFF09,0x3002))) -join '')
    ''
    (@('2. ', (-join [char[]]@(0x9996,0x6B21,0x6253,0x5F00,0x82E5,0x9047,0x5230)), ' Windows SmartScreen ', (-join [char[]]@(0x84DD,0x8272,0x63D0,0x793A,0x300C)), 'Windows ', (-join [char[]]@(0x5DF2,0x4FDD,0x62A4,0x4F60,0x7684,0x7535,0x8111,0x300D))) -join '')
    (@('   ', (-join [char[]]@(0x56E0,0x4E2A,0x4EBA,0x5F00,0x6E90,0x5DE5,0x5177,0x672A,0x8D2D,0x4E70,0x5546,0x4E1A,0x4EE3,0x7801,0x7B7E,0x540D,0x8BC1,0x4E66,0xFF0C,0x9996,0x6B21,0x8FD0,0x884C,0x53EF,0x80FD,0x89E6,0x53D1)), ' SmartScreen ', (-join [char[]]@(0x63D0,0x793A,0xFF1A))) -join '')
    (@('   - ', (-join [char[]]@(0x70B9,0x51FB,0x7A97,0x53E3,0x5DE6,0x4FA7,0x7684,0x300C,0x66F4,0x591A,0x4FE1,0x606F,0x300D,0xFF1B))) -join '')
    (@('   - ', (-join [char[]]@(0x518D,0x70B9,0x51FB,0x5E95,0x90E8,0x51FA,0x73B0,0x7684,0x300C,0x4ECD,0x8981,0x8FD0,0x884C,0x300D,0x5373,0x53EF,0x6B63,0x5E38,0x4F7F,0x7528,0x3002))) -join '')
    ''
    (@('3. ', (-join [char[]]@(0x4F7F,0x7528,0x8BF4,0x660E))) -join '')
    (@('   - ', (-join [char[]]@(0x5168,0x5C40,0x5FEB,0x6377,0x952E,0xFF1A)), 'Alt + Shift + T', (-join [char[]]@(0xFF0C,0x968F,0x65F6,0x5F00,0x59CB,0x6216,0x505C,0x6B62,0x4E00,0x7EC4,0x63D0,0x809B,0x8BAD,0x7EC3,0x3002))) -join '')
    (@('   - ', (-join [char[]]@(0x8BAD,0x7EC3,0x5012,0x6570,0x5B9E,0x65F6,0x663E,0x793A,0x5728,0x6258,0x76D8,0x56FE,0x6807,0x60AC,0x505C,0x63D0,0x793A,0x4E2D,0xFF0C,0x6258,0x76D8,0x56FE,0x6807,0x81EA,0x52A8,0x9002,0x914D)), ' Windows ', (-join [char[]]@(0x6DF1,0x8272)), '/', (-join [char[]]@(0x6D45,0x8272,0x4EFB,0x52A1,0x680F,0x3002))) -join '')
    (@('   - ', (-join [char[]]@(0x53F3,0x952E,0x6216,0x5DE6,0x952E,0x70B9,0x51FB,0x6258,0x76D8,0x56FE,0x6807,0x652F,0x6301,0xFF1A,0x5F00,0x542F,0x6F14,0x793A,0x6A21,0x5F0F)), ' / ', (-join [char[]]@(0x5207,0x6362,0x5317,0x7F8E,0x5FA1,0x4E09,0x5BB6)), ' AI ', (-join [char[]]@(0x76AE,0x80A4)), ' / ', (-join [char[]]@(0x5F00,0x542F,0x672C,0x5730)), ' AI ', (-join [char[]]@(0x4F1A,0x8BDD,0x8054,0x52A8,0xFF08)), 'Claude Code / Codex / Gemini CLI', (-join [char[]]@(0xFF09)), ' / ', (-join [char[]]@(0x5BFC,0x51FA,0x900F,0x660E)), ' GIF ', (-join [char[]]@(0x8868,0x60C5,0x5305,0x5230,0x684C,0x9762)), ' / ', (-join [char[]]@(0x5F00,0x673A,0x542F,0x52A8)), ' / ', (-join [char[]]@(0x4E00,0x952E,0x5378,0x8F7D,0x3002))) -join '')
    (@('   - ', (-join [char[]]@(0x6570,0x636E,0x5B58,0x50A8,0x4F4D,0x7F6E,0xFF1A)), '%APPDATA%\DarioTiGang\state.json', (-join [char[]]@(0xFF08,0x7EAF,0x672C,0x5730,0xFF0C,0x65E0,0x8054,0x7F51,0x9065,0x6D4B,0xFF09,0x3002))) -join '')
    )
    $ReadmeContent = ($ReadmeLines -join "`r`n") + "`r`n"
    $ReadmePath = Join-Path $PackageDir $ReadmeName
    $Utf8WithBom = [System.Text.UTF8Encoding]::new($true)
    [System.IO.File]::WriteAllText($ReadmePath, $ReadmeContent, $Utf8WithBom)

    Write-Host "==> Creating UTF-8 ZIP archive at $ZipPath..."
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    if (Test-Path -LiteralPath $ZipPath) {
        Remove-Item -LiteralPath $ZipPath -Force
    }
    [System.IO.Compression.ZipFile]::CreateFromDirectory(
        $ZipRoot,
        $ZipPath,
        [System.IO.Compression.CompressionLevel]::Optimal,
        $false,
        [System.Text.Encoding]::UTF8
    )

    Write-Host "==> Windows release build complete!"
    Write-Host "  ZIP: $ZipPath"
    Write-Host "  Staging dir: $StagingDir"
} finally {
    Pop-Location
}
