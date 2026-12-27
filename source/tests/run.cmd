@echo off
set CSC=%WINDIR%\Microsoft.NET\Framework64\v4.0.30319\csc.exe
"%CSC%" /nologo /target:exe /platform:x64 /out:%~dp0Fixture.exe %~dp0Fixture.cs || exit /b 1
cd /d %~dp0..
%~dp0Fixture.exe || exit /b 1
%~dp0Tests.exe
exit /b %ERRORLEVEL%
