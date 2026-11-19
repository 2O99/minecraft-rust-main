# Two clients against MpTestServer: "Tester" watches (-WatchArgs) while "Walker" acts (-WalkArgs);
# both save a screenshot. -AfterJoin console lines run once both joined; {TX} {TY} {TZ} (optionally
# {TX+2} etc.) are replaced with the watcher's block coordinates.
#
#   .\mptest2.ps1                                  # Walker is teleported to Tester and walks forward
#   .\mptest2.ps1 -WalkArgs "--delay 7000 --press LSHIFT --hold W,800 --wait 4000"
param(
    [string]$Exe = (Join-Path $PSScriptRoot "..\..\target\release\mc-client.exe"),
    [string]$ServerArgs = "--port 25565 --gamemode creative --world-type flat --seed 1234 --reset",
    [string]$WatchArgs = "--delay 9000 --wait 3000",
    [string]$WalkArgs = "--delay 7000 --hold W,1000 --wait 5000",
    [string]$OutDir = (Join-Path $env:TEMP "mc-mptest"),
    [string]$Out = "mp_watch.png",
    [string]$WalkOut = "mp_walker.png",
    [string[]]$AfterJoin = @("tp Walker Tester")
)
$srv = $PSScriptRoot
$Exe = (Resolve-Path $Exe).Path
$port = if ($ServerArgs -match '--port (\d+)') { $Matches[1] } else { "25565" }
New-Item -ItemType Directory "$OutDir\game", "$OutDir\game2" -Force | Out-Null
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
$wd = Split-Path $Exe
$a1 = "--gameDir `"$OutDir\game`" --username Tester --server localhost:$port --screenshot `"$OutDir\$Out`" $WatchArgs"
$a2 = "--gameDir `"$OutDir\game2`" --username Walker --server localhost:$port --screenshot `"$OutDir\$WalkOut`" $WalkArgs"
$c1 = Start-Process $Exe -ArgumentList $a1 -WorkingDirectory $wd `
    -RedirectStandardOutput "$OutDir\client.out" -RedirectStandardError "$OutDir\client.err" -PassThru -WindowStyle Hidden
$null = $c1.Handle
Start-Sleep -Milliseconds 300
$c2 = Start-Process $Exe -ArgumentList $a2 -WorkingDirectory $wd `
    -RedirectStandardOutput "$OutDir\client2.out" -RedirectStandardError "$OutDir\client2.err" -PassThru -WindowStyle Hidden
$null = $c2.Handle
$t1 = Get-Date
while (@(Select-String "$srv\server.out" -Pattern '^EVENT JOIN' -EA SilentlyContinue).Count -lt 2) {
    Start-Sleep -Milliseconds 100
    if (((Get-Date) - $t1).TotalSeconds -gt 60) { Write-Output "players did not join"; break }
}
Write-Output ("both joined after {0:N1}s" -f ((Get-Date) - $t1).TotalSeconds)
$m = Select-String "$srv\server.out" -Pattern '^EVENT JOIN Tester .*pos=(-?[\d.]+),(-?[\d.]+),(-?[\d.]+)' | Select-Object -First 1
$tp = @(0, 0, 0)
if ($m) { $tp = 1..3 | ForEach-Object { [math]::Floor([double]$m.Matches[0].Groups[$_].Value) } }
foreach ($line in $AfterJoin) {
    if ($line -match '^sleep (\d+)$') { Start-Sleep -Milliseconds ([int]$Matches[1]); continue }
    $l = [regex]::Replace($line, '\{T([XYZ])([+-]\d+(?:\.\d+)?)?\}', {
        param($mm)
        $i = 'XYZ'.IndexOf($mm.Groups[1].Value)
        $v = $tp[$i]
        if ($mm.Groups[2].Success) { $v += [double]$mm.Groups[2].Value }
        "$v"
    })
    Write-Output "console: $l"
    Add-Content "$srv\console.txt" $l
}
if (-not $c1.WaitForExit(180000)) { Write-Output "watcher timed out"; Stop-Process -Id $c1.Id -Force }
if (-not $c2.WaitForExit(180000)) { Write-Output "walker timed out"; Stop-Process -Id $c2.Id -Force }
Write-Output "client exit codes: $($c1.ExitCode) $($c2.ExitCode)"
Add-Content "$srv\console.txt" "stop"
if (-not $p.WaitForExit(60000)) { Write-Output "server did not stop"; Stop-Process -Id $p.Id -Force }
Write-Output "--- watcher stdout"; Get-Content "$OutDir\client.out" | Select-Object -Last 5
Write-Output "--- watcher stderr"; Get-Content "$OutDir\client.err" | Select-String -NotMatch 'wgpu|naga' | Select-Object -Last 12
Write-Output "--- walker stdout"; Get-Content "$OutDir\client2.out" | Select-Object -Last 5
Write-Output "--- walker stderr"; Get-Content "$OutDir\client2.err" | Select-String -NotMatch 'wgpu|naga' | Select-Object -Last 12
Write-Output "--- server events"
Get-Content "$srv\server.out" | Select-String -Pattern '^(EVENT|STOPPED)|Exception|lost connection|Teleported' | Select-Object -Last 30
