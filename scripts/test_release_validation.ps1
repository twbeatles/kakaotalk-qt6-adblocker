#Requires -Version 5.1
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'release_validation.ps1')

function Expect-ReleaseFailure([scriptblock]$Action, [string]$Message) {
    $failed = $false
    try { & $Action } catch {
        if ($_.Exception.Message -notlike "*$Message*") { throw }
        $failed = $true
    }
    if (-not $failed) { throw "Expected release rejection: $Message" }
}

Assert-ReleaseVersion '1.2.3'
Assert-ArtifactVersion '1.2.3' '1.2.3.0' 'fixture'
Expect-ReleaseFailure { Assert-ReleaseVersion '65536.0.0' } 'VERSIONINFO range'
Expect-ReleaseFailure { Assert-ReleaseVersion '1.2.3-beta' } 'x.y.z'
Expect-ReleaseFailure { Assert-ArtifactVersion '1.2.4' '1.2.3.0' 'old app' } 'does not match'
Expect-ReleaseFailure { Assert-ArtifactVersion '1.2.4' '1.2.2.0' 'old helper' } 'does not match'

$repoRoot = Split-Path -Parent $PSScriptRoot

$expiryFixtureDir = Join-Path $repoRoot ('target/release-expiry-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $expiryFixtureDir -Force | Out-Null
function New-ExpiryManifest([string]$Name, [string]$ExpiresAt) {
    if ($ExpiresAt) {
        $body = '{"payload":{"version":"1.2.3","tag":"v1.2.3","expires_at":"' + $ExpiresAt + '"}}'
    } else {
        $body = '{"payload":{"version":"1.2.3","tag":"v1.2.3"}}'
    }
    $path = Join-Path $expiryFixtureDir $Name
    [IO.File]::WriteAllText($path, $body)
    return $path
}
Expect-ReleaseFailure { Assert-UpdateManifestExpiry (New-ExpiryManifest 'expired.json' '2000-01-01T00:00:00Z') } 'expired'
Expect-ReleaseFailure { Assert-UpdateManifestExpiry (New-ExpiryManifest 'bad.json' 'not-a-date') } 'RFC3339'
Assert-UpdateManifestExpiry (New-ExpiryManifest 'ok.json' '2031-01-01T00:00:00Z')
Assert-UpdateManifestExpiry (New-ExpiryManifest 'missing.json' '')
Assert-UpdateManifestExpiry (Join-Path $repoRoot 'update.json')
Remove-Item -Recurse -Force -LiteralPath $expiryFixtureDir
$fixture = Join-Path $repoRoot ('target/release-validation-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $fixture -Force | Out-Null
# git의 stderr 경고(CRLF 등)가 'Stop'과 만나 픽스처 준비를 중단시키지 않게
# 내린다. 실패 검출은 $LASTEXITCODE로 유지한다 (new_release.ps1과 같은 패턴).
& {
    $ErrorActionPreference = 'Continue'
    & git -C $fixture init --quiet -b main
    if ($LASTEXITCODE -ne 0) { throw 'fixture git init failed' }
}
[IO.File]::WriteAllText((Join-Path $fixture 'Cargo.toml'), "[workspace.package]`nversion = `"1.2.3`"`n")
[IO.File]::WriteAllText((Join-Path $fixture 'update.json'), '{"payload":{"version":"1.2.3","tag":"v1.2.3","expires_at":"2031-01-01T00:00:00Z"}}')
& {
    $ErrorActionPreference = 'Continue'
    & git -C $fixture add Cargo.toml update.json
    if ($LASTEXITCODE -ne 0) { throw 'fixture git add failed' }
    & git -C $fixture -c user.name=fixture -c user.email=fixture@example.invalid commit --quiet -m fixture
    if ($LASTEXITCODE -ne 0) { throw 'fixture commit failed' }
}
Assert-ReleasePublishSource $fixture '1.2.3' 'main'
Expect-ReleaseFailure { Assert-ReleasePublishSource $fixture '1.2.4' 'main' } 'committed workspace version'
Expect-ReleaseFailure { Assert-ReleasePublishSource $fixture '1.2.3' 'other' } 'branch'
$untracked = Join-Path $fixture 'unreviewed.rs'
[IO.File]::WriteAllText($untracked, 'unreviewed')
Expect-ReleaseFailure { Assert-ReleasePublishSource $fixture '1.2.3' 'main' } 'clean, reviewed commit'
Remove-Item -LiteralPath $untracked
[IO.File]::AppendAllText((Join-Path $fixture 'Cargo.toml'), "# uncommitted`n")
Expect-ReleaseFailure { Assert-ReleasePublishSource $fixture '1.2.3' 'main' } 'clean, reviewed commit'
if (& git -C $fixture tag --list) { throw 'rejected preparation created a tag' }

# Exercise the real -SkipBuild route with deliberately old Windows binaries.
# Cargo is a stub only for public-key extraction; no private key is accessed.
$fixtureScripts = Join-Path $fixture 'scripts'
$fixtureConfig = Join-Path $fixture 'crates/qt6-app/src'
$fixtureRelease = Join-Path $fixture 'target/release'
New-Item -ItemType Directory -Path $fixtureScripts,$fixtureConfig,$fixtureRelease -Force | Out-Null
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'new_release.ps1') -Destination $fixtureScripts
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'release_validation.ps1') -Destination $fixtureScripts
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'sign_binaries.ps1') -Destination $fixtureScripts
[IO.File]::WriteAllText((Join-Path $fixtureConfig 'config.rs'), 'fixture-public-key')
$fixtureKey = Join-Path $fixture 'test-only.key'
[IO.File]::WriteAllText($fixtureKey, 'not-a-private-key')
$hostImage = [Diagnostics.Process]::GetCurrentProcess().MainModule.FileName
Copy-Item -LiteralPath $hostImage -Destination (Join-Path $fixtureRelease 'kakaotalk-qt6-adblocker.exe')
Copy-Item -LiteralPath $hostImage -Destination (Join-Path $fixtureRelease 'qt6-updater.exe')
function cargo { $global:LASTEXITCODE = 0; 'PUBLIC_B64=fixture-public-key' }
try {
    Expect-ReleaseFailure {
        & (Join-Path $fixtureScripts 'new_release.ps1') -Version '1.2.3' -SkipBuild -KeyFile $fixtureKey
    } 'does not match requested release'
    if (Test-Path -LiteralPath (Join-Path $fixture 'update.json.new')) { throw 'stale binary was signed' }
} finally {
    Remove-Item Function:cargo
}
Write-Host 'release validation fixtures: PASS (no publish, no real key, isolated git repository)'
