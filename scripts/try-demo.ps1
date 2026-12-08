# Opens the app with dummy data, apart from your real data and settings (a development aid).
#
#   .\scripts\try-demo.ps1            # reuse the demo folder (changes you made stay)
#   .\scripts\try-demo.ps1 -Fresh     # start again from fresh dummy data
#
# Events come from a copy of test-data\tracker.db. The portal pages (Add sale, Warranty log,
# Price list) run in demo mode on portal_demo.db: made-up sales, warranty items and prices,
# nothing sent over the network. Settings live in the demo folder too.

param([switch]$Fresh, [switch]$Debug)

$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root ("app\target\" + $(if ($Debug) { "debug" } else { "release" }) + "\EventTracker.exe")
if (-not (Test-Path $exe)) { throw "Build first: cd app; cargo build --release" }
if (Get-Process EventTracker -ErrorAction SilentlyContinue) {
    Write-Warning "Event Tracker is already open. Close it first: only one copy runs at a time, so this would just bring that one to the front."
    return
}

$demo = Join-Path $env:TEMP "pmcet-demo"
if ($Fresh -and (Test-Path $demo)) { Remove-Item -Recurse -Force $demo -Confirm:$false }
$data = Join-Path $demo "data"
$appdata = Join-Path $demo "appdata"
New-Item -ItemType Directory -Force $data, $appdata | Out-Null
if (-not (Test-Path (Join-Path $data "tracker.db"))) {
    Copy-Item (Join-Path $root "test-data\tracker.db") $data
}

$psi = New-Object System.Diagnostics.ProcessStartInfo $exe
$psi.UseShellExecute = $false
$psi.EnvironmentVariables["PMCET_DEMO"] = "1"
$psi.EnvironmentVariables["PMCET_DATA_DIR"] = $data
$psi.EnvironmentVariables["APPDATA"] = $appdata
[System.Diagnostics.Process]::Start($psi) | Out-Null
"Demo running from $demo"
