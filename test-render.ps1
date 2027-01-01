param([string]$Exe="Rustpaper.exe",[string]$Temple="",[string]$ClockProject="")
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$binary = (Resolve-Path (Join-Path $PSScriptRoot $Exe)).Path
$work = Join-Path $env:TEMP ("WallpaperTest-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $work | Out-Null
function Get-SceneFrame($project,$seconds,$name,$expected,$steps=1) {
    $psi = [Diagnostics.ProcessStartInfo]::new()
    $psi.FileName = $binary
    $psi.WorkingDirectory = $work
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.EnvironmentVariables['LOCALAPPDATA'] = $work
    $psi.Arguments = "--capture --time=$seconds --steps=$steps " + '"' + $project + '"'
    $p = [Diagnostics.Process]::Start($psi)
    if (!$p.WaitForExit(90000)) { $p.Kill(); throw "Timeout $name" }
    if ($p.ExitCode -ne 0) { throw "Render failed $name" }
    $report = Join-Path $work 'Wallpaper\scene-report.txt'
    $log = Get-Content $report -Raw
    if ($log -notmatch $expected -or $log -match '(?m)^(setup |draw |update:|before [0-9]|.*(?:SyntaxError|ReferenceError|TypeError|error C[0-9]))') {throw $log}
    Move-Item -LiteralPath $report -Destination (Join-Path $work "$name.txt")
    $out = Join-Path $work "$name.png"
    Move-Item -LiteralPath (Join-Path $work 'Wallpaper-preview.png') -Destination $out
    Write-Host "OK $name"
    return $out
}
function Get-Silhouette($path) {
    $bmp = [Drawing.Bitmap]::new($path)
    try {
        $bg = $bmp.GetPixel(0,0).ToArgb()
        $count = 0
        for($y=0;$y -lt $bmp.Height;$y+=8){
            for($x=0;$x -lt $bmp.Width;$x+=8){
                if($bg -ne $bmp.GetPixel($x,$y).ToArgb()){ $count++ }
            }
        }
        return $count
    } finally { $bmp.Dispose() }
}
$bird = Join-Path $PSScriptRoot 'examples\Flight'
$start = Get-SceneFrame $bird 0 start 'SceneScript 0.phase: OK'
$fold = Get-SceneFrame $bird '0.5' fold 'SceneScript 1.origin: OK'
$loop = Get-SceneFrame $bird 2 loop 'GLSL sky: OK'
if ((Get-FileHash $start).Hash -eq (Get-FileHash $fold).Hash -or (Get-FileHash $loop).Hash -ne (Get-FileHash $start).Hash) {throw 'Animation loop'}
$prism = Join-Path $PSScriptRoot 'examples\Prism'
$custom = Get-SceneFrame $prism 0 custom 'GLSL 3D prism: OK'
$generic = Join-Path $work 'generic'
Copy-Item -LiteralPath $prism -Destination $generic -Recurse
Set-Content (Join-Path $generic 'materials\prism.json') '{"passes":[{"shader":"generic"}]}' -Encoding ASCII
$standard = Get-SceneFrame $generic 0 standard '3D models/gem.mdl: OK'
$n = Get-Silhouette $standard
$m = Get-Silhouette $custom
if($n -lt 100 -or [Math]::Abs($n-$m) -gt 5) {throw "Camera $n / $m"}
Write-Host "Camera $n / $m"
Set-Content (Join-Path $generic 'materials\prism.json') '{"passes":[{"shader":"generic"},{"shader":"prism","blending":"additive","depthwrite":"disabled"}]}' -Encoding ASCII
$multi = Get-SceneFrame $generic 0 multiple 'GLSL 3D prism: OK'
if ((Get-FileHash $multi).Hash -in @((Get-FileHash $standard).Hash,(Get-FileHash $custom).Hash)) {throw 'Expected both material passes'}
if ($ClockProject) {
    $clock = Get-SceneFrame $ClockProject 8 clock 'GLSL 3D crystal: OK' 165
    $report = Get-Content (Join-Path $work 'clock.txt') -Raw
    if ($report -notmatch 'Render instances: (\d+)' -or [int]$Matches[1] -lt 40) {throw $report}
    if (Test-Path -LiteralPath (Join-Path $ClockProject 'models\cone_high\cone_high.mdl')) {
        $cones = New-Item -ItemType Directory -Path (Join-Path $work 'cone-project')
        foreach ($part in 'models','materials','shaders','project.json') {
            Copy-Item -LiteralPath (Join-Path $ClockProject $part) -Destination $cones.FullName -Recurse
        }
        Set-Content (Join-Path $cones.FullName 'scene.json') '{"camera":{"eye":"0 0 38","center":"0 0 0","up":"0 1 0"},"general":{"fov":53},"objects":[{"model":"models/cone_high/cone_high.mdl","origin":"-5 0 0"},{"model":"models/cone_low/cone_low.mdl","origin":"5 0 0"}]}' -Encoding ASCII
        Get-SceneFrame $cones.FullName 3 cones 'GLSL 3D ps2menu_cone_2: OK' | Out-Null
        $log = Get-Content (Join-Path $work 'cones.txt') -Raw
        if ($log -notmatch 'cone_high.mdl: OK' -or $log -notmatch 'cone_low.mdl: OK') {throw $log}
    }
}
if ($Temple) { Get-SceneFrame $Temple 0 temple 'SceneScript 1.text: OK' | Out-Null }
Write-Host "Results in $work"
