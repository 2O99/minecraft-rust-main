@rem Paths shared by build.bat and run.bat. Set any MP_* variable beforehand to override it.
@if not defined MP_JAVA_HOME set "MP_JAVA_HOME=F:\Users\ne\.jdks\corretto-1.8.0_502"
@rem The reference client built by Maven, next to this repository (..\Tellinq-CB-1.7.10).
@if not defined MP_CB_JAR for %%R in ("%~dp0..\..\..\Tellinq-CB-1.7.10\target\CheatBreaker-Production.jar") do @set "MP_CB_JAR=%%~fR"
@if not defined MP_MCLIBS set "MP_MCLIBS=%APPDATA%\.minecraft\libraries"
@set "MP_JAVA=%MP_JAVA_HOME%\bin\java.exe"
@set "MP_JAVAC=%MP_JAVA_HOME%\bin\javac.exe"
@set "MP_LIBCP=%MP_CB_JAR%"
@for %%J in (
  org\apache\logging\log4j\log4j-api\2.0-beta9\log4j-api-2.0-beta9.jar
  org\apache\logging\log4j\log4j-core\2.0-beta9\log4j-core-2.0-beta9.jar
  io\netty\netty-all\4.0.10.Final\netty-all-4.0.10.Final.jar
  com\google\guava\guava\17.0\guava-17.0.jar
  net\sf\trove4j\trove4j\3.0.3\trove4j-3.0.3.jar
  com\google\code\gson\gson\2.2.4\gson-2.2.4.jar
  org\apache\commons\commons-lang3\3.3.2\commons-lang3-3.3.2.jar
  commons-io\commons-io\2.4\commons-io-2.4.jar
  commons-codec\commons-codec\1.9\commons-codec-1.9.jar
  com\mojang\authlib\1.5.21\authlib-1.5.21.jar
  org\lwjgl\lwjgl\lwjgl\2.9.1\lwjgl-2.9.1.jar
  org\lwjgl\lwjgl\lwjgl_util\2.9.1\lwjgl_util-2.9.1.jar
  com\ibm\icu\icu4j-core-mojang\51.2\icu4j-core-mojang-51.2.jar
  net\sf\jopt-simple\jopt-simple\4.6\jopt-simple-4.6.jar
  org\apache\commons\commons-compress\1.8.1\commons-compress-1.8.1.jar
  org\apache\httpcomponents\httpclient\4.3.3\httpclient-4.3.3.jar
  org\apache\httpcomponents\httpcore\4.3.2\httpcore-4.3.2.jar
  commons-logging\commons-logging\1.1.3\commons-logging-1.1.3.jar
  java3d\vecmath\1.5.2\vecmath-1.5.2.jar
  com\paulscode\soundsystem\20120107\soundsystem-20120107.jar
  com\mojang\realms\1.3.5\realms-1.3.5.jar
  tv\twitch\twitch\5.16\twitch-5.16.jar
  net\java\jinput\jinput\2.0.5\jinput-2.0.5.jar
  net\java\jutils\jutils\1.0.0\jutils-1.0.0.jar
  oshi-project\oshi-core\1.1\oshi-core-1.1.jar
  net\java\dev\jna\jna\3.4.0\jna-3.4.0.jar
  net\java\dev\jna\platform\3.4.0\platform-3.4.0.jar
) do @call set "MP_LIBCP=%%MP_LIBCP%%;%MP_MCLIBS%\%%J"
