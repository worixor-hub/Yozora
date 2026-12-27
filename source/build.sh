#!/bin/sh
# Cross-compile on Linux (needs mono-devel). Output: dist/Yozora
set -e
cd "$(dirname "$0")"
rm -rf dist && mkdir -p dist/Yozora/ui
api=/usr/lib/mono/4.8-api
mcs -langversion:5 -noconfig -nostdlib -r:$api/mscorlib.dll -r:$api/System.dll -target:winexe -platform:x64 -optimize+ -out:dist/Yozora/Yozora.exe -win32manifest:src/app.manifest \
  -r:$api/System.Windows.Forms.dll -r:$api/System.Drawing.dll -r:$api/System.Web.Extensions.dll -r:$api/System.Core.dll \
  -r:$api/Facades/netstandard.dll \
  -r:lib/Microsoft.Web.WebView2.Core.dll -r:lib/Microsoft.Web.WebView2.WinForms.dll src/*.cs
cp lib/*.dll lib/WebView2-LICENSE.txt dist/Yozora/
cp ui/* dist/Yozora/ui/
mkdir -p dist/Yozora/filters && cp filters/* dist/Yozora/filters/
