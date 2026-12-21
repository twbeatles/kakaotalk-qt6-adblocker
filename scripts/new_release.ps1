#Requires -Version 5.1
# NOTE: 이 파일은 UTF-8 BOM으로 저장되어 있다. PS 5.1 파서가 비ASCII(§·→)를
# 깨뜨리므로 BOM을 제거하지 말 것. CI의 구문 검사가 이를 고정한다.
<#
.SYNOPSIS
  다른 PC에서도 동일한 릴리스를 갱신하는 진입점. 기본은 드라이런(게시 안 함).
.EXAMPLE
  .\scripts\new_release.ps1 -Version 0.1.4
  .\scripts\new_release.ps1 -Version 0.1.4 -SkipBuild -Publish
  .\scripts\new_release.ps1 -Version 0.1.4 -RequireCodeSign   # 인증서 필수 (scripts/sign_binaries.ps1)
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$Version,
    [string]$KeyFile = (Join-Path $env:USERPROFILE '.qt6adb\update_signing.key'),
    [string]$ExpiresAt = '',
    [switch]$SkipBuild,
    [switch]$Publish,
    [switch]$RequireCodeSign,
    [string]$Remote = 'origin',
    [string]$Branch = 'main'
)
$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
. (Join-Path $PSScriptRoot 'release_validation.ps1')
. (Join-Path $PSScriptRoot 'sign_binaries.ps1')
Push-Location $repoRoot
try {
    Assert-ReleaseVersion $Version
    if ($Publish) {
        if (-not $SkipBuild) { throw '-Publish requires -SkipBuild: publish only previously prepared, reviewed artifacts.' }
        Assert-ReleasePublishSource $repoRoot $Version $Branch
        if ([string]::IsNullOrWhiteSpace($ExpiresAt)) {
            $prepared = Get-Content (Join-Path $repoRoot 'update.json') -Raw -Encoding UTF8 | ConvertFrom-Json
            $ExpiresAt = $prepared.payload.expires_at
        }
    }
    $tag = "v$Version"
    if ([string]::IsNullOrWhiteSpace($ExpiresAt)) {
        $ExpiresAt = (Get-Date).ToUniversalTime().AddYears(1).ToString('yyyy-MM-ddTHH:mm:ssZ')
    }
    if ($ExpiresAt -notmatch '^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$') { throw "ExpiresAt must be UTC 'YYYY-MM-DDTHH:mm:ssZ'" }
    if (-not (Test-Path $KeyFile)) { throw "서명키 없음: $KeyFile (docs/RELEASE.md §2 참조)" }

    # --- 1) Cargo.toml 버전 정합 (개행·인코딩 보존: 불필요한 diff 방지) ---
    $cargoToml = Join-Path $repoRoot 'Cargo.toml'
    $text = Get-Content $cargoToml -Raw
    if ($text -match '\[workspace\.package\][^\[]*?version\s*=\s*"([^"]+)"') {
        $current = $Matches[1]
        if ($current -ne $Version) {
            Write-Host "version: $current -> $Version"
            $raw = [IO.File]::ReadAllText($cargoToml)
            $eol = if ($raw.Contains("`r`n")) { "`r`n" } else { "`n" }
            $hadTrailing = $raw.EndsWith($eol)
            $lines = $raw -split "`r?`n"
            $inPkg = $false
            for ($i = 0; $i -lt $lines.Count; $i++) {
                if ($lines[$i] -match '^\[workspace\.package\]') { $inPkg = $true; continue }
                if ($inPkg -and $lines[$i] -match '^\[.*\]') { $inPkg = $false }
                if ($inPkg -and $lines[$i] -match '^version\s*=') {
                    $lines[$i] = "version = `"$Version`""
                    break
                }
            }
            $out = $lines -join $eol
            if ($hadTrailing) { $out += $eol }
            [IO.File]::WriteAllText($cargoToml, $out, [Text.UTF8Encoding]::new($false))
        } else {
            Write-Host "version: $Version (already set)"
        }
    } else {
        throw 'Cargo.toml [workspace.package] version not found'
    }

    # --- 2) 키-코드 정합 (공개키 불일치 시 여기서 중단) ---
    # cargo의 stderr 경고(예: 증분 캐시 하드링크)가 $ErrorActionPreference='Stop'과
    # 만나 종료 오류로 바뀌지 않게 리다이렉션 구간에서만 Continue로 내린다.
    $pubOut = & {
        $ErrorActionPreference = 'Continue'
        cargo run --quiet -p qt6-app --example sign_update -- --key-file $KeyFile --public-key 2>&1
    }
    if ($LASTEXITCODE -ne 0) { throw "서명키 읽기 실패:`n$pubOut" }
    $pubLine = $pubOut | Where-Object { "$_" -match '^PUBLIC_B64=' } | Select-Object -First 1
    if (-not $pubLine) { throw "공개키 추출 실패:`n$pubOut" }
    $pubKey = ([string]$pubLine).Substring(11).Trim()
    $configText = Get-Content (Join-Path $repoRoot 'crates/qt6-app/src/config.rs') -Raw
    if ($configText -notmatch [regex]::Escape($pubKey)) {
        Write-Warning '키 파일의 공개키가 config.rs UPDATE_PUBLIC_KEY_B64와 다릅니다.'
        Write-Warning "key file public: $pubKey"
        Write-Warning '새 키라면 config.rs에 반영 후 커밋하세요 (docs/RELEASE.md §2). 계속하면 구 설치본 자동 업데이트가 끊깁니다.'
        throw '공개키 불일치로 중단합니다. 의도된 교체면 config.rs를 먼저 갱신하세요.'
    }
    Write-Host 'key: public key matches config.rs'

    # --- E-04: 최신 실기 리플로우 공개 증거 안내 (경고만, 차단 안 함) ---
    $evidence = Get-ChildItem (Join-Path $repoRoot 'evidence/public/reflow-*.json') -ErrorAction SilentlyContinue |
        Sort-Object Name -Descending | Select-Object -First 1
    if ($null -eq $evidence) {
        Write-Warning 'E-04: evidence/public/reflow-*.json 없음. 릴리스 전 .\scripts\live_reflow_check.ps1를 실행하고 요약 JSON을 커밋하세요 (docs/RELEASE.md §4-1).'
    } else {
        try {
            $summary = Get-Content $evidence.FullName -Raw -Encoding UTF8 | ConvertFrom-Json
            $evDate = $evidence.BaseName -replace '^reflow-', ''
            $missing = @('evidence_id', 'target_version', 'target_sha256', 'verdict', 'observed_at') | Where-Object {
                $null -eq $summary.$_
            }
            if ($missing.Count -gt 0) {
                Write-Warning ("E-04: latest evidence lacks schema keys: {0} ({1})" -f ($missing -join ', '), $evidence.Name)
            }
            Write-Host ("E-04: latest live reflow evidence: {0} (target {1})" -f $evDate, $summary.target_version)
        } catch {
            Write-Warning ("E-04: latest evidence unreadable: {0}" -f $evidence.Name)
        }
    }

    # --- 3) 빌드 ---
    if (-not $SkipBuild) {
        Write-Host '==> native helper build'
        & (Join-Path $repoRoot 'scripts/build_native_reflow.ps1')
        if ($LASTEXITCODE -ne 0) { throw 'native helper build failed' }
        # 코드 서명 (UX-012): 앱이 헬퍼·업데이터를 빌드 시점에 내장하므로 먼저 서명한다.
        $signed = Invoke-CodeSign -Path (Join-Path $repoRoot 'target/reflow-helper/qt6-reflow.exe') -Require:$RequireCodeSign
        Write-Host '==> cargo build --release (updater first: app embeds it as fallback)'
        & {
            # cargo의 stderr 진행 출력이 Stop과 만나 종료 오류로 바뀌지 않게 내린다.
            $ErrorActionPreference = 'Continue'
            cargo build --release -p qt6-updater
        }
        if ($LASTEXITCODE -ne 0) { throw 'updater build failed' }
        if ($signed) { [void](Invoke-CodeSign -Path (Join-Path $repoRoot 'target/release/qt6-updater.exe') -Require) }
        & {
            $ErrorActionPreference = 'Continue'
            cargo build --release -p qt6-app
        }
        if ($LASTEXITCODE -ne 0) { throw 'release build failed' }
        # update.json 해시는 서명이 끝난 EXE로 계산한다 (아래 4단계).
        if ($signed) { [void](Invoke-CodeSign -Path (Join-Path $repoRoot 'target/release/kakaotalk-qt6-adblocker.exe') -Require) }
    }
    $exe = Join-Path $repoRoot 'target/release/kakaotalk-qt6-adblocker.exe'
    $helper = Join-Path $repoRoot 'target/release/qt6-updater.exe'
    if (-not (Test-Path $exe)) { throw "missing: $exe" }
    if (-not (Test-Path $helper)) { throw "missing: $helper" }
    Assert-ReleaseArtifacts $Version $exe $helper

    # --- 4) 서명 (update.json) ---
    $newJson = Join-Path $repoRoot 'update.json.new'
    $signArgs = @('run', '--quiet', '-p', 'qt6-app', '--example', 'sign_update', '--',
        '--key-file', $KeyFile,
        '--exe', $exe,
        '--version', $Version,
        '--tag', $tag,
        '--expires-at', $ExpiresAt,
        '--out', $newJson)
    Write-Host "==> sign $tag (expires $ExpiresAt)"
    $prevJson = Join-Path $repoRoot 'update.json'
    if (Test-Path $prevJson) {
        $backup = Join-Path $repoRoot "update.json.prev-$tag.bak"
        Copy-Item -Force $prevJson $backup
        Write-Host "backed up previous manifest: $backup (*.bak는 git 추적 제외)"
    }
    & {
        $ErrorActionPreference = 'Continue'
        cargo @signArgs
    }
    if ($LASTEXITCODE -ne 0) { throw 'signing failed' }
    Move-Item -Force $newJson (Join-Path $repoRoot 'update.json')
    Write-Host 'wrote update.json'

    # --- 5) 서명 검증 (임베디드 키 기준) ---
    Write-Host '==> verify manifest'
    & {
        $ErrorActionPreference = 'Continue'
        cargo test --quiet -p qt6-app committed_update_json
    }
    if ($LASTEXITCODE -ne 0) { throw 'manifest verification failed' }
    & {
        $ErrorActionPreference = 'Continue'
        cargo test --quiet -p qt6-app verifies_signed_manifest_and_rejects_forgery
    }
    if ($LASTEXITCODE -ne 0) { throw 'signature unit test failed' }

    # --- 6) 산출물 조립 (CI와 동일 레이아웃) ---
    $dist = Join-Path $repoRoot 'dist'
    New-Item -ItemType Directory -Force -Path $dist | Out-Null
    Remove-Item (Join-Path $dist '*') -Recurse -Force -ErrorAction SilentlyContinue
    Copy-Item $exe $dist/
    Copy-Item $helper $dist/
    Copy-Item (Join-Path $repoRoot 'profiles') (Join-Path $dist 'profiles') -Recurse
    Copy-Item (Join-Path $repoRoot 'update.json') $dist/
    $zip = Join-Path $repoRoot 'kakaotalk-qt6-adblocker-windows-x64.zip'
    if (Test-Path $zip) { Remove-Item $zip -Force }
    Compress-Archive -Path (Join-Path $dist '*') -DestinationPath $zip -Force
    $sha = (Get-FileHash $exe -Algorithm SHA256).Hash.ToLower()
    $size = (Get-Item $exe).Length
    Write-Host "exe sha256: $sha"
    Write-Host "exe size:   $size"
    Write-Host "zip:        $zip"

    # --- 7) 게시 안내 (기본은 여기서 종료) ---
    Write-Host ''
    Write-Host '다음 명령으로 게시합니다 (검토 후 실행):'
    Write-Host "  git add Cargo.toml Cargo.lock update.json crates/qt6-app/src/config.rs"
    Write-Host "  git commit -m `"release: $tag`""
    Write-Host "  git tag $tag"
    Write-Host "  git push $Remote $Branch $tag"
    Write-Host "  gh release create $tag target/release/kakaotalk-qt6-adblocker.exe target/release/qt6-updater.exe update.json kakaotalk-qt6-adblocker-windows-x64.zip --verify-tag --draft --title $tag --generate-notes"
    Write-Host "  gh release edit $tag --draft=false --latest"

    if ($Publish) {
        # Recheck after signing/preparation: no tag may point to stale source.
        Assert-ReleasePublishSource $repoRoot $Version $Branch
        Write-Host "==> publish $tag"
        # git/gh의 stderr 진행 출력이 $ErrorActionPreference='Stop'과 만나
        # 성공한 푸시도 중단으로 오인된다 (v0.1.14 게시에서 실측).
        # cargo 호출부와 같은 리다이렉션 구간 패턴으로 내린다.
        & {
            $ErrorActionPreference = 'Continue'
            git tag $tag
            if ($LASTEXITCODE -ne 0) { throw "git tag failed (이미 존재하면 수동 확인)" }
            git push $Remote $Branch $tag
            if ($LASTEXITCODE -ne 0) { throw 'git push failed' }
            gh release create $tag $exe $helper $prevJson $zip --verify-tag --draft --title $tag --generate-notes
            if ($LASTEXITCODE -ne 0) { throw 'Creating draft and staging release assets failed' }
            gh release edit $tag --draft=false --latest
            if ($LASTEXITCODE -ne 0) { throw 'Publishing the prepared release draft failed' }
        }
        Write-Host "published $tag"
    } else {
        Write-Host '(드라이런: -Publish 없이 게시하지 않았습니다.)'
    }
} finally {
    Pop-Location
}
