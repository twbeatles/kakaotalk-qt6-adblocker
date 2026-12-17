#Requires -Version 5.1
# Read-only gates shared by release preparation and its isolated tests.
function Assert-ReleaseVersion([string]$Version) {
    if ($Version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+$') {
        throw 'Release version must be x.y.z'
    }
    foreach ($component in $Version.Split('.')) {
        $number = 0
        if (-not [uint16]::TryParse($component, [ref]$number)) {
            throw "Release component exceeds the Windows VERSIONINFO range: $component"
        }
    }
}

function Assert-ArtifactVersion([string]$Version, [string]$ProductVersion, [string]$Label) {
    Assert-ReleaseVersion $Version
    if ($ProductVersion.Trim() -ne "$Version.0") {
        throw "$Label product version '$ProductVersion' does not match requested release '$Version.0'. Rebuild both EXEs."
    }
}

function Assert-ReleaseArtifacts([string]$Version, [string]$Exe, [string]$Helper) {
    foreach ($artifact in @($Exe, $Helper)) {
        if (-not (Test-Path -LiteralPath $artifact -PathType Leaf)) {
            throw "Missing release artifact: $artifact"
        }
        $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($artifact)
        Assert-ArtifactVersion $Version $info.ProductVersion $artifact
    }
}

function Assert-ReleasePublishSource([string]$RepoRoot, [string]$Version, [string]$Branch) {
    Assert-ReleaseVersion $Version
    # git의 stderr 경고가 'Stop'과 만나 게이트를 중단시키지 않게 내린다.
    # 실패 검출은 $LASTEXITCODE로 유지한다 (호출부와 같은 패턴).
    $actual = & { $ErrorActionPreference = 'Continue'; git -C $RepoRoot branch --show-current }
    if ($LASTEXITCODE -ne 0 -or "$actual".Trim() -ne $Branch) {
        throw "Publish must run on branch '$Branch' (current: '$actual')."
    }
    $dirty = & { $ErrorActionPreference = 'Continue'; git -C $RepoRoot status --porcelain --untracked-files=normal }
    if ($LASTEXITCODE -ne 0 -or $dirty) {
        throw 'Publish requires a clean, reviewed commit. Prepare without -Publish, review and commit the changes first.'
    }
    $cargo = [IO.File]::ReadAllText((Join-Path $RepoRoot 'Cargo.toml'))
    if ($cargo -notmatch '\[workspace\.package\][^\[]*?version\s*=\s*"([^"]+)"' -or $Matches[1] -ne $Version) {
        throw 'Requested version is not the committed workspace version. Prepare and commit first.'
    }
    $manifest = Get-Content -LiteralPath (Join-Path $RepoRoot 'update.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    if ($manifest.payload.version -ne $Version -or $manifest.payload.tag -ne "v$Version") {
        throw 'Committed manifest does not describe the requested release.'
    }
}

# Manifest expiry gate. Missing expires_at passes (runtime treats it as
# non-expiring); a present value must be valid UTC RFC3339 and in the
# future, otherwise the update channel fails closed. Warn under 90 days.
function Assert-UpdateManifestExpiry([string]$ManifestPath) {
    $manifest = Get-Content -LiteralPath $ManifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
    $expiresAt = $manifest.payload.expires_at
    if (-not $expiresAt) { return }
    try {
        $expiry = [DateTime]::Parse($expiresAt, $null, [Globalization.DateTimeStyles]::RoundtripKind)
    } catch {
        throw "Update manifest expiry is not valid UTC RFC3339: $expiresAt"
    }
    $remaining = $expiry.ToUniversalTime() - [DateTime]::UtcNow
    if ($remaining.TotalSeconds -le 0) {
        throw "Update manifest expired at $expiresAt. Renew via scripts/new_release.ps1."
    }
    if ($remaining.TotalDays -lt 90) {
        Write-Warning "Update manifest expires in $([int]$remaining.TotalDays) days ($expiresAt). Renew soon."
    }
}
