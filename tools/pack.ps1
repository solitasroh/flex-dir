#Requires -Version 7
# Velopack 패키지를 만든다 (spec/06 §14, §16).
#
#   pwsh -File tools/pack.ps1
#   pwsh -File tools/pack.ps1 -SignParams '/a /fd sha256 /tr http://timestamp.digicert.com /td sha256'
#   pwsh -File tools/pack.ps1 -WhatIf        # 빌드·포장 없이 어떤 버전으로 포장할지만 알린다
#
# 버전의 정본은 Cargo.toml 의 [workspace.package] version 하나다. 빌드가 그 값을 exe 의 버전
# 리소스와 설정 화면 표기에 넣고, 이 스크립트가 같은 값을 패키지 버전으로 쓴다. 그래서 버전
# 인자를 받지 않는다: 여기서만 다른 값을 주면 패키지와 앱이 서로 다른 버전을 말한다.
#
# 기존 설치본(C# 판, Velopack 1.2.0 으로 포장)이 이 패키지를 자기 업데이트로 받으려면 아래가
# 그대로여야 한다: 패키지 id `flex-dir`, 채널 `win`(vpk 기본값), 주 실행 파일 `FlexDir.Host.exe`,
# 0.9.4 보다 큰 버전, 같은 GitHub 피드. 올리기(`vpk upload github`)는 이 스크립트가 하지 않는다.
#
# exe 에 박히는 아이콘과 버전 리소스는 여기서 넣지 않는다. 그것은 crates/flexdir 의 빌드가 할 일이다.

[CmdletBinding(SupportsShouldProcess)]
param(
    [string] $OutputDir = 'Releases',
    # signtool.exe 에 넘길 인자. 없으면 서명하지 않는다.
    [string] $SignParams
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

# 현장의 설치본이 이미 돌리는 버전. 이보다 크지 않은 패키지는 그 설치본을 갱신하지 못한다.
$installed = [semver] '0.9.4'

$root = Split-Path -Parent $PSScriptRoot

$manifest = Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw
$match = [regex]::Match($manifest, '(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)"')
if (-not $match.Success) {
    throw 'Cargo.toml 의 [workspace.package] 에서 version 을 찾지 못했다.'
}
$version = $match.Groups[1].Value

if ([semver] $version -le $installed) {
    Write-Warning "버전 $version 은 기존 설치본($installed)보다 크지 않다. 이 패키지를 올려도 기존 설치본은 갱신되지 않는다. 릴리스하려면 Cargo.toml 의 [workspace.package] version 을 올린 뒤 다시 포장한다."
}

if (-not $PSCmdlet.ShouldProcess("flex-dir $version", 'Velopack 패키지를 만든다')) {
    return
}

if (-not (Get-Command vpk -ErrorAction SilentlyContinue)) {
    throw 'vpk 가 없다. `dotnet tool install -g vpk` 로 설치한다.'
}

Push-Location $root
try {
    cargo build --release -p flexdir
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build 가 실패했다 (exit $LASTEXITCODE)."
    }

    # Cargo 는 bin 이름에 점을 받지 않으므로 여기서 기존 설치본의 주 실행 파일 이름으로 바꾼다.
    $stage = Join-Path $root 'target/pack/FlexDir.Host'
    if (Test-Path -LiteralPath $stage) {
        Remove-Item -LiteralPath $stage -Recurse -Force
    }
    New-Item -ItemType Directory -Path $stage | Out-Null
    Copy-Item -LiteralPath (Join-Path $root 'target/release/flexdir.exe') -Destination (Join-Path $stage 'FlexDir.Host.exe')

    $arguments = @(
        'pack'
        '--packId', 'flex-dir'
        '--packVersion', $version
        '--packDir', $stage
        '--mainExe', 'FlexDir.Host.exe'
        '--icon', (Join-Path $root 'assets/flex-dir.ico')
        '--outputDir', (Join-Path $root $OutputDir)
    )
    if ($SignParams) {
        $arguments += @('--signParams', $SignParams)
    }

    vpk @arguments
    if ($LASTEXITCODE -ne 0) {
        throw "vpk pack 가 실패했다 (exit $LASTEXITCODE)."
    }
    Write-Host "flex-dir $version 패키지: $(Join-Path $root $OutputDir)"
}
finally {
    Pop-Location
}
