# The encrypted login against MpTestServer --online (run build.bat once first). The server's session
# service lets every join through and prints EVENT AUTH <name> <serverHash>.
#
#   .\onlinetest.ps1            the client joins through a LAN entry: NetHandlerLoginClient lets the
#                               session service's refusal pass for LAN servers, so an offline session
#                               reaches the encrypted PLAY state (EVENT AUTH, EVENT JOIN, the world).
#   .\onlinetest.ps1 -Direct    --server localhost: not a LAN server, so an offline session stops at
#                               "Failed to login: Invalid session" (the real session server answers).
#
# The LAN announcement ("[MOTD]..[/MOTD][AD]port[/AD]") is sent straight to the detector's port from
# 127.0.0.1, so the entry reads 127.0.0.1:port; the server only listens on loopback. The clicks are for
# 854x480 (GUI scale 2): Multiplayer, the first LAN entry, Join Server.
param(
    [string]$Exe = (Join-Path $PSScriptRoot "..\..\target\release\mc-client.exe"),
    [string]$OutDir = (Join-Path $env:TEMP "mc-onlinetest"),
    [string]$Out = "online.png",
    [string]$Name = "Tester",
    [switch]$Direct,
    [int]$WaitMs = 12000
)
$srv = $PSScriptRoot
$Exe = (Resolve-Path $Exe).Path
New-Item -ItemType Directory "$OutDir\game" -Force | Out-Null
Remove-Item "$srv\console.txt", "$srv\server.out", "$srv\server.err" -ErrorAction SilentlyContinue
New-Item -ItemType File "$srv\console.txt" | Out-Null
$p = Start-Process "$srv\run.bat" -ArgumentList "--port 25565 --gamemode survival --world-type flat --seed 1234 --reset --online --console-file console.txt" `
    -WorkingDirectory $srv -RedirectStandardOutput "$srv\server.out" -RedirectStandardError "$srv\server.err" -PassThru -WindowStyle Hidden
$null = $p.Handle
$t0 = Get-Date
while (-not (Select-String "$srv\server.out" -Pattern '^READY \d+' -Quiet -EA SilentlyContinue)) {
    Start-Sleep -Milliseconds 200
    if (((Get-Date) - $t0).TotalSeconds -gt 120) { Write-Output "server did not start"; break }
    if ($p.HasExited) { Write-Output "server exited"; Get-Content "$srv\server.out", "$srv\server.err" | Select-Object -Last 20; exit 1 }
}
Write-Output ("server ready after {0:N1}s" -f ((Get-Date) - $t0).TotalSeconds)
$lan = $null
if ($Direct) {
    $cargs = "--gameDir `"$OutDir\game`" --username $Name --server localhost:25565 --screenshot `"$OutDir\$Out`" --size 854x480 --delay 9000 --wait 2000"
} else {
    $lan = Start-Job {
        $udp = New-Object System.Net.Sockets.UdpClient (New-Object System.Net.IPEndPoint ([Net.IPAddress]::Loopback, 0))
        $bytes = [Text.Encoding]::UTF8.GetBytes("[MOTD]Online test[/MOTD][AD]25565[/AD]")
        $ep = New-Object System.Net.IPEndPoint ([Net.IPAddress]::Loopback, 4445)
        for ($i = 0; $i -lt 400; $i++) { [void]$udp.Send($bytes, $bytes.Length, $ep); Start-Sleep -Milliseconds 250 }
    }
    $cargs = "--gameDir `"$OutDir\game`" --username $Name --screenshot `"$OutDir\$Out`" --size 854x480 --delay 2000 " +
        "--click 427,300 --hold LSHIFT,20000 --click 427,176 --click 217,395 --wait $WaitMs"
}
$c = Start-Process $Exe -ArgumentList $cargs -WorkingDirectory (Split-Path $Exe) `
    -RedirectStandardOutput "$OutDir\client.out" -RedirectStandardError "$OutDir\client.err" -PassThru -WindowStyle Hidden
$null = $c.Handle
if (-not $c.WaitForExit(120000)) { Write-Output "client timed out"; Stop-Process -Id $c.Id -Force }
Write-Output "client exit code: $($c.ExitCode)"
if ($lan) { Stop-Job $lan; Remove-Job $lan }
Add-Content "$srv\console.txt" "stop"
if (-not $p.WaitForExit(60000)) { Write-Output "server did not stop"; Stop-Process -Id $p.Id -Force }
Write-Output "--- client stdout"; Get-Content "$OutDir\client.out" | Select-Object -Last 5
Write-Output "--- client stderr"; Get-Content "$OutDir\client.err" | Select-String -NotMatch 'wgpu|naga' | Select-Object -Last 15
Write-Output "--- server events"
Get-Content "$srv\server.out" | Select-String -Pattern '^(EVENT|STOPPED)|Exception|lost connection' | Select-Object -Last 30
