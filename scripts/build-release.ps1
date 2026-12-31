# 红尘之音 Windows 发布打包脚本
# 用法（在仓库根目录执行）：
#   powershell -ExecutionPolicy Bypass -File scripts\build-release.ps1
#   powershell -ExecutionPolicy Bypass -File scripts\build-release.ps1 -Version 0.1.0 -SkipInstaller
param(
    [string]$Version = "",
    [string]$ExePath = "",
    [switch]$SkipInstaller
)

$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($Version)) {
    $cargo = [IO.File]::ReadAllText((Join-Path $RepoRoot "Cargo.toml"))
    $m = [regex]::Match($cargo, '(?s)\[workspace\.package\].*?version\s*=\s*"([^"]+)"')
    if (-not $m.Success) { throw "无法从 Cargo.toml 读取 workspace 版本" }
    $Version = $m.Groups[1].Value
}
if ([string]::IsNullOrWhiteSpace($ExePath)) {
    $ExePath = Join-Path $RepoRoot ".local\build-env\cargo-target\release\jiyin-app.exe"
    if (-not (Test-Path -LiteralPath $ExePath)) {
        $ExePath = Join-Path $RepoRoot "target\release\jiyin-app.exe"
    }
}
if (-not (Test-Path -LiteralPath $ExePath)) {
    $alt = Join-Path $RepoRoot "target\release\jiyin.exe"
    if (Test-Path -LiteralPath $alt) { $ExePath = $alt } else { throw "找不到 Release 主程序：$ExePath；请先执行 cargo build --release -p jiyin-app" }
}

$Dist = Join-Path $RepoRoot ".local\dist"
New-Item -ItemType Directory -Force -Path $Dist | Out-Null
$BaseName = "HongChenZhiYin-v$Version-win-x64"
$PortableDirName = "$BaseName-portable"
$Staging = Join-Path ([IO.Path]::GetTempPath()) ("hc-release-" + [Guid]::NewGuid().ToString("N").Substring(0, 8))
$PortableDir = Join-Path $Staging $PortableDirName
$InstallerStage = Join-Path $Staging "installer"
New-Item -ItemType Directory -Force -Path $PortableDir, $InstallerStage | Out-Null

try {
    # ---------- 纯净便携版：不含 packs、样式包、舞台组件、缓存或用户数据 ----------
    Copy-Item -LiteralPath $ExePath -Destination (Join-Path $PortableDir "jiyin.exe")
    Copy-Item -LiteralPath (Join-Path $RepoRoot "LICENSE") -Destination (Join-Path $PortableDir "LICENSE")
    Copy-Item -LiteralPath (Join-Path $RepoRoot "packaging\jiyin-portable.cmd") -Destination (Join-Path $PortableDir "jiyin-portable.cmd")
    $readme = [IO.File]::ReadAllText((Join-Path $RepoRoot "packaging\便携版使用说明.txt"), [Text.Encoding]::UTF8)
    $readme = $readme.Replace("0.1.0", $Version)
    [IO.File]::WriteAllText((Join-Path $PortableDir "使用说明.txt"), $readme, [Text.UTF8Encoding]::new($true))
    $zipPath = Join-Path $Dist "$BaseName-portable.zip"
    if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath -Force }
    Compress-Archive -Path $PortableDir -DestinationPath $zipPath -CompressionLevel Optimal
    Write-Host "便携版：$zipPath"

    # ---------- NSIS 安装版 ----------
    if (-not $SkipInstaller) {
        $makensis = (Get-Command makensis -ErrorAction SilentlyContinue).Source
        if (-not $makensis) {
            foreach ($candidate in @("C:\msys64\mingw64\bin\makensis.exe", "C:\Program Files (x86)\NSIS\makensis.exe", "C:\Program Files\NSIS\makensis.exe")) {
                if (Test-Path -LiteralPath $candidate) { $makensis = $candidate; break }
            }
        }
        if (-not $makensis) { throw "找不到 makensis.exe，请安装 NSIS 3 或加 -SkipInstaller 跳过安装包" }

        Copy-Item -LiteralPath $ExePath -Destination (Join-Path $InstallerStage "jiyin.exe")
        Copy-Item -LiteralPath (Join-Path $RepoRoot "LICENSE") -Destination (Join-Path $InstallerStage "LICENSE")
        Copy-Item -LiteralPath (Join-Path $RepoRoot "ico\icon.ico") -Destination (Join-Path $InstallerStage "icon.ico")
        [IO.File]::WriteAllText((Join-Path $InstallerStage "使用说明.txt"), $readme, [Text.UTF8Encoding]::new($true))
        $nsi = [IO.File]::ReadAllText((Join-Path $RepoRoot "packaging\installer.nsi"), [Text.Encoding]::UTF8)
        if ($Version -ne "0.1.0") {
            $nsi = $nsi.Replace('!define APP_VERSION "0.1.0"', "!define APP_VERSION `"$Version`"")
            $nsi = $nsi.Replace('OutFile "HongChenZhiYin-v0.1.0-win-x64-Setup.exe"', "OutFile `"HongChenZhiYin-v$Version-win-x64-Setup.exe`"")
            $nsi = $nsi.Replace('VIProductVersion "0.1.0.0"', "VIProductVersion `"$Version.0`"")
            $nsi = $nsi.Replace('"FileVersion" "0.1.0.0"', "`"FileVersion`" `"$Version.0`"")
            $nsi = $nsi.Replace('"ProductVersion" "0.1.0"', "`"ProductVersion`" `"$Version`"")
            $nsi = $nsi.Replace('红尘之音 0.1.0', "红尘之音 $Version")
        }
        $nsiPath = Join-Path $InstallerStage "installer.nsi"
        [IO.File]::WriteAllText($nsiPath, $nsi, [Text.UTF8Encoding]::new($true))
        Push-Location $InstallerStage
        try {
            & $makensis $nsiPath
            if ($LASTEXITCODE -ne 0) { throw "makensis 失败，退出码 $LASTEXITCODE" }
        } finally {
            Pop-Location
        }
        $setupName = "$BaseName-Setup.exe"
        $setupOut = Join-Path $InstallerStage $setupName
        if (-not (Test-Path -LiteralPath $setupOut)) { throw "安装包未生成：$setupOut" }
        Copy-Item -LiteralPath $setupOut -Destination (Join-Path $Dist $setupName) -Force
        Write-Host "安装版：$(Join-Path $Dist $setupName)"
    }

    # ---------- 校验和 ----------
    $lines = Get-ChildItem -LiteralPath $Dist -File |
        Where-Object { $_.Name -like "HongChenZhiYin-v$Version-*" } |
        Sort-Object Name |
        ForEach-Object { $h = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLower(); "$h  $($_.Name)" }
    [IO.File]::WriteAllLines((Join-Path $Dist "SHA256SUMS.txt"), $lines, [Text.UTF8Encoding]::new($false))
    Write-Host "已写入：$(Join-Path $Dist 'SHA256SUMS.txt')"
} finally {
    Remove-Item -LiteralPath $Staging -Recurse -Force -ErrorAction SilentlyContinue
}
