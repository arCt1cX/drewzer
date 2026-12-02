# Aggiorna Drewzer sul PC con l'ultima build riuscita di GitHub Actions.
# Uso:  .\tools\update-pc.ps1 [-Branch tv] [-Dest D:\Programmi\Drewzer]
param([string]$Branch = "tv", [string]$Dest = "D:\Programmi\Drewzer", [string]$Repo = "arCt1cX/drewzer")
$ErrorActionPreference = "Continue"

# ultima build con l'exe Windows pronto (anche se un altro job è fallito)
$runs = gh run list --repo $Repo --branch $Branch --workflow build --limit 10 --json databaseId,status | ConvertFrom-Json
$exe = $null
foreach ($r in $runs | Where-Object { $_.status -eq "completed" }) {
    $run = $r.databaseId
    $tmp = Join-Path $env:TEMP "drewzer-update-$run"
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
    gh run download $run --repo $Repo --name Drewzer-windows --dir $tmp 2>$null
    if (Test-Path (Join-Path $tmp "Drewzer.exe")) { $exe = Join-Path $tmp "Drewzer.exe"; break }
}
if (-not $exe) { Write-Host "Nessuna build Windows disponibile su '$Branch'."; exit 1 }

# chiudi Drewzer se è aperto (la libreria in DrewzerData non viene toccata)
Get-Process drewzer -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$Dest*" } | ForEach-Object {
    $_.CloseMainWindow() | Out-Null
    if (-not $_.WaitForExit(3000)) { Stop-Process -Id $_.Id -Force }
}
$target = Join-Path $Dest "Drewzer.exe"
if (Test-Path $target) { Copy-Item $target "$target.old" -Force }
Copy-Item $exe $target -Force
Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
Write-Host "Drewzer aggiornato (build $run). Versione precedente: $target.old"
