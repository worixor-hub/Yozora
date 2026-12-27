@echo off
rem Rebuild on Windows with the C# compiler that ships with .NET Framework. Not tested on Windows yet.
cd /d %~dp0
set CSC=%WINDIR%\Microsoft.NET\Framework64\v4.0.30319\csc.exe
if not exist dist\Yozora\ui mkdir dist\Yozora\ui
"%CSC%" /nologo /target:winexe /platform:x64 /optimize+ /out:dist\Yozora\Yozora.exe /win32manifest:src\app.manifest /r:System.Web.Extensions.dll /r:System.Windows.Forms.dll /r:System.Drawing.dll /r:System.Core.dll /r:lib\Microsoft.Web.WebView2.Core.dll /r:lib\Microsoft.Web.WebView2.WinForms.dll src\*.cs || exit /b 1
copy /y lib\*.dll dist\Yozora\ >nul
copy /y lib\WebView2-LICENSE.txt dist\Yozora\ >nul
copy /y ui\* dist\Yozora\ui\ >nul
if not exist dist\Yozora\filters mkdir dist\Yozora\filters
copy /y filters\* dist\Yozora\filters\ >nul
echo Built dist\Yozora\Yozora.exe
