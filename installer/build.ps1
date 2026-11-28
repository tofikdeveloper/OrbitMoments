param(
    [string]$Compiler = 'C:\Program Files\Inno Setup 7\ISCC.exe',
    [string]$AppExe,
    [string]$FFmpegDir,
    [switch]$QaBuild
)
# Builds the Orbit Moments installer. Bundles ffmpeg.exe (+ its license) from -FFmpegDir or the one on PATH,
# and the WebView2 bootstrapper from Orbit Browser's installer/vendor folder when it's available.
$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
if (!$AppExe) { $AppExe = Join-Path $project 'target\release\OrbitMoments.exe' }
$AppExe = (Resolve-Path -LiteralPath $AppExe).Path
if ((Get-Item -LiteralPath $AppExe).VersionInfo.ProductName -ne 'Orbit Moments') { throw 'Build the branded release OrbitMoments.exe first.' }
if (!$FFmpegDir) { $FFmpegDir = Split-Path -Parent (Get-Command ffmpeg -ErrorAction Stop).Source }
$license = Join-Path (Split-Path -Parent $FFmpegDir) 'LICENSE'
if (!(Test-Path -LiteralPath (Join-Path $FFmpegDir 'LICENSE'))) {
    $stage = Join-Path $project 'work\ffmpeg-stage'
    New-Item -ItemType Directory -Force -Path $stage | Out-Null
    Copy-Item -LiteralPath (Join-Path $FFmpegDir 'ffmpeg.exe') $stage -Force
    Copy-Item -LiteralPath $license (Join-Path $stage 'LICENSE') -Force
    $FFmpegDir = $stage
}
$version = (Get-Item -LiteralPath $AppExe).VersionInfo.ProductVersion
$output = Join-Path (Split-Path -Parent $project) ''
if ($QaBuild) { $output = Join-Path $project 'work\installer-qa' }
New-Item -ItemType Directory -Force -Path $output | Out-Null
$isccArgs = @('/Q', "/DAppExe=$AppExe", "/DFFmpegDir=$FFmpegDir", "/DAppVersion=$version", "/O$output")
$webview = Join-Path $project '..\orbit-rust\installer\vendor\MicrosoftEdgeWebview2Setup.exe'
if (Test-Path -LiteralPath $webview) {
    $sig = Get-AuthenticodeSignature -LiteralPath $webview
    if ($sig.Status -eq 'Valid' -and $sig.SignerCertificate.Subject -match 'O=Microsoft Corporation') { $isccArgs += "/DWebView2Bootstrapper=$((Resolve-Path $webview).Path)" }
}
if ($QaBuild) {
    $qa = ([guid]::NewGuid().ToString('N')).Substring(0, 10)
    $isccArgs += '/DQaBuild=1'; $isccArgs += "/DQaId=$qa"
}
$isccArgs += (Join-Path $PSScriptRoot 'OrbitMoments.iss')
& $Compiler @isccArgs
if ($LASTEXITCODE -ne 0) { throw "ISCC failed: $LASTEXITCODE" }
if ($QaBuild) {
    @{ appId = "OrbitMoments.InstallerQA.$qa"; appName = "Orbit Moments QA $qa"; file = (Join-Path $output 'Orbit-Moments-QA-Setup.exe') } | ConvertTo-Json | Set-Content (Join-Path $output 'qa.json') -Encoding utf8
}
Get-ChildItem $output -Filter 'Orbit-Moments*Setup.exe' | Select-Object Name, @{n='MB';e={[math]::Round($_.Length/1MB,1)}}
