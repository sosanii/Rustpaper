param([switch]$Tests,[string]$OutputName="Rustpaper.exe")
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
& "$PSScriptRoot/webview-build.ps1"
$root = Join-Path $env:LOCALAPPDATA 'WallpaperBuild'
if (Test-Path "$root\cargo\bin\cargo.exe") {
    $env:RUSTUP_HOME = "$root\rust"
    $env:CARGO_HOME = "$root\cargo"
    $env:CARGO_TARGET_DIR = "$root\target"
    $env:Path = "$root;$root\cargo\bin;$env:Path"
    $env:Path += ";$(rustc --print sysroot)\bin"
}
if ((rustc -vV) -match "host: x86_64-pc-windows-gnu") {
    $link = @("-C","linker=rust-lld","-C","linker-flavor=ld.lld","-C","link-arg=-m","-C","link-arg=i386pep")
    if ($Tests) {
        $messages = cargo rustc --release --locked --tests --message-format=json -- @link
        if ($LASTEXITCODE -ne 0) {
            $messages | ForEach-Object { (ConvertFrom-Json $_).message.rendered } | Out-Host
            throw "Test build failed"
        }
        $testExe = $messages | ForEach-Object { ConvertFrom-Json $_ } | Where-Object { $_.executable -and $_.profile.test } | Select-Object -Last 1 -ExpandProperty executable
        & $testExe --include-ignored --test-threads=1 | Out-Host
        if ($LASTEXITCODE -ne 0) { throw "Tests failed" }
    }
    cargo rustc --release --locked -- @link
} else {
    if ($Tests) {
        cargo test --release --locked -- --include-ignored --test-threads=1
        if ($LASTEXITCODE -ne 0) { throw "Tests failed" }
    }
    cargo build --release --locked
}
if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
Copy-Item -LiteralPath "$target\release\Rustpaper.exe" -Destination (Join-Path $PSScriptRoot $OutputName)




