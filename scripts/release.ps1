# Publish a new version: bumps the version, runs the checks, commits, tags and pushes.
# GitHub Actions then builds the exe and creates the release; installed apps offer it on their next start.
#
#   .\scripts\release.ps1 2.1.0
#   .\scripts\release.ps1 2.1.0 -Notes "Faster startup; fixed shop colors"
#   .\scripts\release.ps1 2.1.0 -SkipChecks    # skip the local clippy + tests run

param(
  [Parameter(Mandatory = $true, Position = 0)][string]$Version,
  [string]$Notes = "",
  [switch]$SkipChecks
)
$ErrorActionPreference = "Stop"
Set-Location (Split-Path $PSScriptRoot -Parent)
# .NET file calls below use the process directory, not PowerShell's location.
[Environment]::CurrentDirectory = (Get-Location).Path

$Version = $Version.TrimStart("vV")
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Use a version like 2.1.0" }
if (git status --porcelain) { throw "Commit or stash your changes first." }

# The app is the pure-Rust crate in app/. Its version is what the updater compares
# and what CI checks the tag against.
$cargo = "app/Cargo.toml"
$text = [IO.File]::ReadAllText($cargo)
$current = [regex]::Match($text, '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
if ([version]$Version -le [version]$current) { throw "New version $Version must be higher than $current." }

$text = [regex]::Replace($text, '(?m)^version\s*=\s*"[^"]+"', "version = `"$Version`"", 1)
[IO.File]::WriteAllText($cargo, $text)

Push-Location app
try {
  # Keep Cargo.lock in step so the CI build (--locked) doesn't need to change it.
  # cargo reports on stderr; Windows PowerShell would treat that as an error here.
  $ErrorActionPreference = "Continue"
  cargo update -p event-tracker --offline 2>$null | Out-Null
  $ErrorActionPreference = "Stop"
  if (-not $SkipChecks) {
    cargo clippy --all-targets --locked -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw "clippy failed; fix it or rerun with -SkipChecks." }
    cargo test --locked
    if ($LASTEXITCODE -ne 0) { throw "Tests failed; fix them or rerun with -SkipChecks." }
  }
} catch {
  Pop-Location
  git checkout -- $cargo app/Cargo.lock
  throw
}
Pop-Location

git add $cargo app/Cargo.lock
git commit -m "Release v$Version"
if ($Notes) { git tag -a "v$Version" -m $Notes } else { git tag -a "v$Version" -m "v$Version" }
git push origin HEAD "v$Version"

Write-Host "Pushed v$Version. The build runs at: https://github.com/$((git remote get-url origin) -replace '.*github.com[:/]','' -replace '\.git$','')/actions"
