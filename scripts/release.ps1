#Requires -Version 7.0
<#
.SYNOPSIS
Builds the installer, and with -Publish puts it on GitHub as a release.

.DESCRIPTION
The version comes from Cargo.toml. Steps:
  1. cargo build --release --locked, without the paths of this PC in the exe
  2. target\release\THIRD_PARTY_LICENSES.txt (scripts\third-party-licenses.ps1)
  3. target\installer\soundpeats-pc-setup-<version>.exe (Inno Setup, installer\soundpeats-pc.iss)
     and its .sha256, which the app's updater checks the download against
  4. Only with -Publish: tag v<version>, push the tag and create the GitHub release with both
     files. The working tree must be clean and main pushed.

.EXAMPLE
pwsh scripts\release.ps1             # build and check the installer locally
pwsh scripts\release.ps1 -Publish    # then publish it
#>
param(
    [switch] $Publish,
    # Build only from crates already in ~/.cargo/registry.
    [switch] $Offline,
    # Path of ISCC.exe when Inno Setup 6 is not in a usual place.
    [string] $Iscc
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$rustFlags = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location $root
try {
    $version = (Select-String -LiteralPath Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    $tag = "v$version"
    Write-Host "soundpeats-pc $version"

    if ($Publish) {
        if (git status --porcelain) { throw 'Commit or stash your changes first.' }
        if ((git branch --show-current) -ne 'main') { throw 'Publish from main.' }
        git fetch --quiet origin main
        if ((git rev-parse HEAD) -ne (git rev-parse origin/main)) { throw 'Push main first (HEAD differs from origin/main).' }
        git rev-parse --quiet --verify "refs/tags/$tag" | Out-Null
        if ($LASTEXITCODE -eq 0) { throw "Tag $tag exists already: raise the version in Cargo.toml." }
        if (git ls-remote --tags origin "refs/tags/$tag") { throw "Tag $tag exists on GitHub already." }
    }

    # Panic messages name source files. Those of the crates are in the user's folder, so the exe
    # would tell the user name.
    $cargoHome = $env:CARGO_HOME ? $env:CARGO_HOME : (Join-Path $env:USERPROFILE '.cargo')
    $env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$root=app" -join [char]0x1F
    $cargoArgs = @('build', '--release', '--locked')
    if ($Offline) { $cargoArgs += '--offline' }
    cargo @cargoArgs
    if ($LASTEXITCODE) { throw 'cargo build failed' }
    $exe = [System.Text.Encoding]::Latin1.GetString([System.IO.File]::ReadAllBytes("$root\target\release\soundpeats-pc.exe"))
    $user = [regex]::Escape((Split-Path $env:USERPROFILE -Leaf))
    if ($exe -match "(?i)users[\\/_]$user[\\/_].{0,60}") { throw "The exe tells the user name: $($Matches[0])" }

    & (Join-Path $PSScriptRoot 'third-party-licenses.ps1') -Output target\release\THIRD_PARTY_LICENSES.txt -Offline:$Offline

    if (-not $Iscc) {
        $Iscc = @(
            "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
            "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
            "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
        ) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
        if (-not $Iscc) { $Iscc = (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source }
        if (-not $Iscc) { throw 'Inno Setup 6 (ISCC.exe) not found: install it or pass -Iscc.' }
    }
    & $Iscc /Q "/DAppVersion=$version" installer\soundpeats-pc.iss
    if ($LASTEXITCODE) { throw 'Inno Setup failed' }

    $name = "soundpeats-pc-setup-$version.exe"
    $setup = Join-Path $root "target\installer\$name"
    $hash = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash.ToLowerInvariant()
    Set-Content -LiteralPath "$setup.sha256" -Value "$hash  $name" -Encoding ascii
    Write-Host "$setup`n  SHA-256 $hash"

    if ($Publish) {
        git tag -a $tag -m $tag
        git push origin $tag
        if ($LASTEXITCODE) { throw 'pushing the tag failed' }
        gh release create $tag $setup "$setup.sha256" --title $tag --generate-notes --verify-tag
        if ($LASTEXITCODE) { throw 'gh release create failed (the tag is pushed already)' }
    } else {
        Write-Host 'Built locally. Run with -Publish to release it.'
    }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $rustFlags
    Pop-Location
}
