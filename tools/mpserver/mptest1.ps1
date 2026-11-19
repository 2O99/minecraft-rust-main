# One client against MpTestServer: starts the server (run build.bat once first), runs mc-client in
# capture mode with -ClientArgs, sends -AfterJoin console lines once the player joined ("sleep <ms>"
# pauses between them), stops the server and prints the client's stderr and the server's events
# (EVENT CLICK / TRANSACTION / CREATIVE / CLOSE for container packets, LEAVE with the inventory).
#
#   .\mptest1.ps1 -AfterJoin @("setslot Tester 0 1 10") `
#       -ClientArgs "--size 854x480 --delay 9000 --key E --click 282,374 --wait 1500"
#   .\mptest1.ps1 -ServerArgs "--port 25565 --gamemode creative --world-type flat --seed 1234 --reset" `
#       -AfterJoin @("sleep 13000", "gamemode 0 Tester") -ClientArgs "--delay 9000 --key E --wait 7000"
param(
    [string]$Exe = (Join-Path $PSScriptRoot "..\..\target\release\mc-client.exe"),
    [string]$ServerArgs = "--port 25565 --gamemode survival --world-type flat --seed 1234 --reset",
    [string]$ClientArgs = "--size 854x480 --delay 9000 --wait 2000",
    [string]$OutDir = (Join-Path $env:TEMP "mc-mptest"),
    [string]$Out = "mp1.png",
    [string]$Name = "Tester",
    # Console lines sent once the player has joined; "sleep <ms>" waits instead.
    [string[]]$AfterJoin = @()
)
$srv = $PSScriptRoot
$Exe = (Resolve-Path $Exe).Path
$port = if ($ServerArgs -match '--port (\d+)') { $Matches[1] } else { "25565" }
New-Item -ItemType Directory "$OutDir\game" -Force | Out-Null
Remove-Item "$srv\console.txt", "$srv\server.out", "$srv\server.err" -ErrorAction SilentlyContinue
New-Item -ItemType File "$srv\console.txt" | Out-Null
$p = Start-Process "$srv\run.bat" -ArgumentList "$ServerArgs --console-file console.txt" -WorkingDirectory $srv `
    -RedirectStandardOutput "$srv\server.out" -RedirectStandardError "$srv\server.err" -PassThru -WindowStyle Hidden
$null = $p.Handle
$t0 = Get-Date
while (-not (Select-String "$srv\server.out" -Pattern '^READY \d+' -Quiet -EA SilentlyContinue)) {
    Start-Sleep -Milliseconds 200
    if (((Get-Date) - $t0).TotalSeconds -gt 120) { Write-Output "server did not start"; break }
    if ($p.HasExited) { Write-Output "server exited"; Get-Content "$srv\server.out", "$srv\server.err" | Select-Object -Last 20; exit 1 }
}
Write-Output ("server ready after {0:N1}s" -f ((Get-Date) - $t0).TotalSeconds)
$cargs = "--gameDir `"$OutDir\game`" --username $Name --server localhost:$port --screenshot `"$OutDir\$Out`" $ClientArgs"
$c = Start-Process $Exe -ArgumentList $cargs -WorkingDirectory (Split-Path $Exe) `
    -RedirectStandardOutput "$OutDir\client.out" -RedirectStandardError "$OutDir\client.err" -PassThru -WindowStyle Hidden
$null = $c.Handle
$t1 = Get-Date
while (-not (Select-String "$srv\server.out" -Pattern '^EVENT JOIN' -Quiet -EA SilentlyContinue)) {
    Start-Sleep -Milliseconds 100
    if (((Get-Date) - $t1).TotalSeconds -gt 60) { Write-Output "player did not join"; break }
    if ($c.HasExited) { Write-Output "client exited before joining"; break }
}
Write-Output ("joined after {0:N1}s" -f ((Get-Date) - $t1).TotalSeconds)
foreach ($line in $AfterJoin) {
    if ($line -match '^sleep (\d+)$') { Start-Sleep -Milliseconds ([int]$Matches[1]); continue }
    Write-Output "console: $line"
    Add-Content "$srv\console.txt" $line
}
if (-not $c.WaitForExit(180000)) { Write-Output "client timed out"; Stop-Process -Id $c.Id -Force }
Write-Output "client exit code: $($c.ExitCode)"
Add-Content "$srv\console.txt" "stop"
if (-not $p.WaitForExit(60000)) { Write-Output "server did not stop"; Stop-Process -Id $p.Id -Force }
Write-Output "--- client stdout"; Get-Content "$OutDir\client.out" | Select-Object -Last 5
Write-Output "--- client stderr"; Get-Content "$OutDir\client.err" | Select-String -NotMatch 'wgpu|naga' | Select-Object -Last 15
Write-Output "--- server events"
Get-Content "$srv\server.out" | Select-String -Pattern '^(SETSLOT|EVENT|STOPPED)|Exception|lost connection|> ' | Select-Object -Last 60
