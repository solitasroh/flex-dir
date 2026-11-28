#Requires -Version 7
# Velopack 패키지를 만든다 (spec/06 §14, §16).
#
#   pwsh -File tools/pack.ps1                       # 버전은 Cargo.toml 의 workspace 버전
#   pwsh -File tools/pack.ps1 -Version 0.9.5 -SignParams '/a /fd sha256 /tr http://timestamp.digicert.com /td sha256'
#
# 기존 설치본(C# 판, Velopack 1.2.0 으로 포장)이 이 패키지를 자기 업데이트로 받으려면 아래가
# 그대로여야 한다: 패키지 id `flex-dir`, 채널 `win`(vpk 기본값), 주 실행 파일 `FlexDir.Host.exe`,
# 0.9.4 보다 큰 버전, 같은 GitHub 피드. 올리기(`vpk upload github`)는 이 스크립트가 하지 않는다.
#
# exe 에 박히는 아이콘과 버전 리소스는 여기서 넣지 않는다. 그것은 crates/flexdir 의 빌드가 할 일이다.

[CmdletBinding()]
param(
    [string] $Version,
    [string] $OutputDir = 'Releases',
    # signtool.exe 에 넘길 인자. 없으면 서명하지 않는다.
    [string] $SignParams
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

$root = Split-Path -Parent $PSScriptRoot

if (-not $Version) {
    $manifest = Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw
    $match = [regex]::Match($manifest, '(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)"')
    if (-not $match.Success) {
        throw 'Cargo.toml 의 [workspace.package] 에서 version 을 찾지 못했다.'
    }
    $Version = $match.Groups[1].Value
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
        '--packVersion', $Version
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
    Write-Host "flex-dir $Version 패키지: $(Join-Path $root $OutputDir)"
}
finally {
    Pop-Location
}
