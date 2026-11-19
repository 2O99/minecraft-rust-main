@echo off
rem Starts the test server in this folder (world in .\world). Arguments go to MpTestServer, e.g.
rem   run.bat --port 25565 --gamemode creative --world-type flat --seed 1234
rem   run.bat --help
rem Console commands are read from stdin; "stop" saves and exits. From a shell that cannot keep stdin
rem open, add --console-file console.txt and append lines to that file (echo stop>>console.txt).
rem stdout lines for scripts: "READY <port>", "EVENT JOIN|CHAT|LEAVE ...", "STOPPED".
setlocal
call "%~dp0mpenv.bat"
cd /d "%~dp0"
if not exist "classes\MpTestServer.class" (echo classes\MpTestServer.class not found: run build.bat first& exit /b 1)
"%MP_JAVA%" -Xms256M -Xmx1G -Djava.awt.headless=true -Dfile.encoding=UTF-8 -Duser.language=en -Duser.country=US -Dlog4j.configurationFile=log4j2-mpserver.xml -cp "classes;%MP_LIBCP%" MpTestServer %*
exit /b %ERRORLEVEL%
