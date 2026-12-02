# Aggiorna Drewzer sul PC con l'ultima build riuscita di GitHub Actions.
# Uso:  .\tools\update-pc.ps1 [-Branch tv] [-Dest D:\Programmi\Drewzer]
param([string]$Branch = "tv", [string]$Dest = "D:\Programmi\Drewzer", [string]$Repo = "arCt1cX/drewzer")
$ErrorActionPreference = "Continue"

$run = gh run list --repo $Repo --branch $Branch --workflow build --status success --limit 1 --json databaseId --jq ".[0].databaseId"
if (-not $run) { Write-Host "Nessuna build riuscita su '$Branch'."; exit 1 }
$tmp = Join-Path $env:TEMP "drewzer-update-$run"
Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
gh run download $run --repo $Repo --name Drewzer-windows --dir $tmp
$exe = Join-Path $tmp "Drewzer.exe"
if (-not (Test-Path $exe)) { Write-Host "Download fallito."; exit 1 }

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
