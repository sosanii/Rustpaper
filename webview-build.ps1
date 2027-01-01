Push-Location "$PSScriptRoot\src\webview"
try {
    & "$env:windir\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:exe /platform:x64 /optimize+ /r:Microsoft.Web.WebView2.Core.dll /r:Microsoft.Web.WebView2.WinForms.dll Workshop.cs
    if ($LASTEXITCODE -ne 0) {throw 'WebView2 build failed'}
} finally {Pop-Location}
