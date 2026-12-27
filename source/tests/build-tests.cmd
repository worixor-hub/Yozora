@echo off
rem Build the unit tests. Before running: python tests\fixture.py, then start tests\Tests.exe from the source folder.
set CSC=%WINDIR%\Microsoft.NET\Framework64\v4.0.30319\csc.exe
"%CSC%" /nologo /target:exe /platform:x64 /out:%~dp0Tests.exe /r:System.Web.Extensions.dll /r:System.Core.dll %~dp0..\src\Nav.cs %~dp0..\src\Store.cs %~dp0..\src\Blocker.cs %~dp0..\src\Import.cs %~dp0Tests.cs || exit /b 1
echo Built tests\Tests.exe
