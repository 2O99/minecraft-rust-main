@echo off
rem Compiles MpTestServer.java into .\classes against the CheatBreaker jar and the 1.7.10 libraries.
setlocal
call "%~dp0mpenv.bat"
cd /d "%~dp0"

set "MISSING=0"
if not exist "%MP_JAVAC%" (echo missing: %MP_JAVAC%& set "MISSING=1")
for %%F in ("%MP_LIBCP:;=" "%") do if not exist %%F (echo missing: %%~F& set "MISSING=1")
if "%MISSING%"=="1" (echo BUILD FAILED: fix the paths in mpenv.bat or set MP_JAVA_HOME / MP_CB_JAR / MP_MCLIBS& exit /b 1)

if not exist classes mkdir classes
"%MP_JAVAC%" -encoding UTF-8 -source 1.8 -target 1.8 -XDignore.symbol.file -cp "%MP_LIBCP%" -d classes MpTestServer.java
if errorlevel 1 (echo BUILD FAILED& exit /b 1)
echo BUILD OK: %~dp0classes
exit /b 0
