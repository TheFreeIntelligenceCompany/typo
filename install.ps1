<#
.SYNOPSIS
  Typo managed installer for Windows (x86_64).

.DESCRIPTION
  Installs an immutable `releases-v1` layout compatible with `typo update --self`:
    $Root\managed-install.json
    $Root\current-version
    $Root\releases\<version>\bin\typo.exe
    $BinDir\typo.cmd

.EXAMPLE
  irm https://raw.githubusercontent.com/TheFreeIntelligenceCompany/typo/main/install.ps1 | iex
#>
[CmdletBinding()]
param(
    [string]$Version = $env:TYPO_VERSION,
    [string]$Root = $(if ($env:TYPO_INSTALL_ROOT) { $env:TYPO_INSTALL_ROOT } else { Join-Path $env:LOCALAPPDATA "typo" }),
    [string]$BinDir = $(if ($env:TYPO_BIN_DIR) { $env:TYPO_BIN_DIR } else { Join-Path (Join-Path $env:LOCALAPPDATA "typo") "bin" }),
    [switch]$NoPathUpdate
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

$Repo = "TheFreeIntelligenceCompany/typo"
$DefaultLatestUrl = "https://api.github.com/repos/$Repo/releases/latest"
$DefaultDownloadBase = "https://github.com/$Repo/releases/download"
$Target = "x86_64-pc-windows-msvc"

if ([Environment]::Is64BitOperatingSystem -eq $false) {
    throw "Unsupported Windows architecture: 64-bit Windows is required."
}

$Headers = @{
    "User-Agent" = "typo-installer/1"
    "Accept"     = "application/json"
}

if ([string]::IsNullOrWhiteSpace($Version)) {
    $LatestUrl = if ($env:PI_LATEST_VERSION_URL) { $env:PI_LATEST_VERSION_URL } else { $DefaultLatestUrl }
    $Latest = Invoke-RestMethod -Uri $LatestUrl -Headers $Headers
    if ($Latest.PSObject.Properties.Name -contains "tag_name" -and $Latest.tag_name) {
        $Version = [string]$Latest.tag_name
    } elseif ($Latest.PSObject.Properties.Name -contains "version" -and $Latest.version) {
        $Version = [string]$Latest.version
    } else {
        throw "Could not determine latest Typo version from $LatestUrl"
    }
}
$ReleaseRef = $Version.Trim()
if ($ReleaseRef.StartsWith("freepi-v", [System.StringComparison]::Ordinal)) {
    $ReleasePrefix = "freepi-v"
    $Version = $ReleaseRef.Substring($ReleasePrefix.Length)
    $ReleaseTagExplicit = $true
} elseif ($ReleaseRef.StartsWith("v", [System.StringComparison]::Ordinal)) {
    $ReleasePrefix = "v"
    $Version = $ReleaseRef.Substring(1)
    $ReleaseTagExplicit = $true
} else {
    # A bare version tries current FreePi tags and then legacy v-tags.
    $ReleasePrefix = "freepi-v"
    $Version = $ReleaseRef
    $ReleaseTagExplicit = $false
}
$SemVerPattern = '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-((0|[1-9][0-9]*|[0-9A-Za-z-]*[A-Za-z-][0-9A-Za-z-]*)(\.(0|[1-9][0-9]*|[0-9A-Za-z-]*[A-Za-z-][0-9A-Za-z-]*))*))?(\+[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$'
if ($Version -notmatch $SemVerPattern) {
    throw "Invalid semantic version in release reference '$ReleaseRef'."
}
$ReleaseTag = "$ReleasePrefix$Version"

if ($env:PI_INSTALLER_API_BASE) {
    $ReleaseBases = @("$($env:PI_INSTALLER_API_BASE.TrimEnd('/'))/$Version")
} else {
    $ReleaseBases = @("$DefaultDownloadBase/$ReleaseTag")
    if (-not $ReleaseTagExplicit) {
        $ReleaseBases += "$DefaultDownloadBase/v$Version"
    }
}

Write-Host "Installing typo v$Version ($Target)..."

$Entry = $null
$ReleaseBase = $null
foreach ($CandidateBase in $ReleaseBases) {
    $CandidateEntry = $null
    $CandidateManifestFound = $false
    try {
        $Agg = Invoke-RestMethod -Uri "$CandidateBase/manifest.json" -Headers $Headers
        $CandidateManifestFound = $true
        if ($Agg.PSObject.Properties.Name -contains "artifacts" -and $Agg.artifacts.PSObject.Properties.Name -contains $Target) {
            $CandidateEntry = $Agg.artifacts.$Target
        }
    } catch {
        $CandidateEntry = $null
    }

    if ($null -eq $CandidateEntry) {
        try {
            $CandidateEntry = Invoke-RestMethod -Uri "$CandidateBase/typo-$Version-$Target.manifest.json" -Headers $Headers
            $CandidateManifestFound = $true
        } catch {
            $CandidateEntry = $null
        }
    }
    if ($null -ne $CandidateEntry) {
        $Entry = $CandidateEntry
        $ReleaseBase = $CandidateBase
        break
    }
    if ($CandidateManifestFound) {
        # A published manifest without a usable target entry is an error; do not
        # hide it by falling back to a different tag for the same version.
        break
    }
}
if ($null -eq $Entry) {
    throw "No release manifest found for typo v$Version ($Target) at $($ReleaseBases -join ' or ')."
}

$ArchiveName = [string]$Entry.archive
$ExpectedSha = ([string]$Entry.sha256).Trim().ToLowerInvariant()
if ([string]::IsNullOrWhiteSpace($ArchiveName) -or $ExpectedSha.Length -ne 64) {
    throw "Release manifest for $Target is missing a valid archive or sha256."
}

if ($ArchiveName -match '^(https?|file)://') {
    $ArchiveUrl = $ArchiveName
} elseif ($ArchiveName.Contains("..") -or $ArchiveName.Contains("/") -or $ArchiveName.Contains("\")) {
    throw "Unsafe archive path '$ArchiveName' in manifest."
} else {
    $ArchiveUrl = "$ReleaseBase/$ArchiveName"
}

$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("typo-install-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $TmpDir -Force | Out-Null

try {
    $ArchivePath = Join-Path $TmpDir "archive.zip"
    Invoke-WebRequest -Uri $ArchiveUrl -Headers @{ "User-Agent" = "typo-installer/1" } -OutFile $ArchivePath

    $ActualSha = (Get-FileHash -Path $ArchivePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($ActualSha -ne $ExpectedSha) {
        throw "SHA-256 verification failed for $ArchiveName (expected $ExpectedSha, got $ActualSha)"
    }

    $ExtractDir = Join-Path $TmpDir "extract"
    Expand-Archive -Path $ArchivePath -DestinationPath $ExtractDir -Force

    # Reject reparse points / symlinks
    $Reparse = Get-ChildItem -Path $ExtractDir -Recurse -Force | Where-Object { ($_.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0 }
    if ($Reparse) {
        throw "Refusing to install archive containing symlinks/reparse points."
    }

    $TopEntries = @(Get-ChildItem -Path $ExtractDir -Force)
    if ($TopEntries.Count -eq 1 -and $TopEntries[0].PSIsContainer) {
        $PayloadDir = $TopEntries[0].FullName
    } else {
        $PayloadDir = $ExtractDir
    }

    $ExePath = Join-Path $PayloadDir "bin\typo.exe"
    if (-not (Test-Path -LiteralPath $ExePath -PathType Leaf)) {
        throw "Release archive does not contain bin\typo.exe."
    }

    $ActualVer = (& $ExePath --version).Trim()
    if ($ActualVer -ne $Version) {
        throw "Installed binary reported version '$ActualVer', expected '$Version'."
    }

    New-Item -ItemType Directory -Path (Join-Path $Root "releases") -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $Root "staging") -Force | Out-Null
    New-Item -ItemType Directory -Path $BinDir -Force | Out-Null

    $ResolvedRoot = (Resolve-Path -LiteralPath $Root).Path
    $ReleaseDest = Join-Path (Join-Path $ResolvedRoot "releases") $Version
    if (Test-Path -LiteralPath $ReleaseDest) {
        Remove-Item -LiteralPath $ReleaseDest -Recurse -Force
    }
    Move-Item -LiteralPath $PayloadDir -Destination $ReleaseDest

    $MarkerJson = @"
{
  "kind": "pi-managed-install",
  "schemaVersion": 1,
  "layout": "releases-v1"
}
"@
    $MarkerPath = Join-Path $ResolvedRoot "managed-install.json"
    [System.IO.File]::WriteAllText($MarkerPath, $MarkerJson + "`n", [System.Text.UTF8Encoding]::new($false))

    $CurrentTmp = Join-Path $ResolvedRoot ("current-version.tmp." + $PID)
    [System.IO.File]::WriteAllText($CurrentTmp, "$Version`n", [System.Text.UTF8Encoding]::new($false))
    Move-Item -LiteralPath $CurrentTmp -Destination (Join-Path $ResolvedRoot "current-version") -Force

    $ShimContent = @"
@echo off
setlocal
set "TYPO_ROOT=$ResolvedRoot"
if defined TYPO_INSTALL_ROOT set "TYPO_ROOT=%TYPO_INSTALL_ROOT%"
set /p TYPO_VER=<"%TYPO_ROOT%\current-version"
set "PI_MANAGED_INSTALL_ROOT=%TYPO_ROOT%"
set "PI_PACKAGE_DIR=%TYPO_ROOT%\releases\%TYPO_VER%"
"%TYPO_ROOT%\releases\%TYPO_VER%\bin\typo.exe" %*
"@
    $ShimPath = Join-Path $BinDir "typo.cmd"
    [System.IO.File]::WriteAllText($ShimPath, $ShimContent, [System.Text.Encoding]::ASCII)

    if (-not $NoPathUpdate) {
        $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
        $Entries = @($UserPath -split ";" | Where-Object { $_ -ne "" })
        if ($Entries -notcontains $BinDir) {
            $NewPath = if ($UserPath) { "$UserPath;$BinDir" } else { $BinDir }
            [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
            Write-Host "Added $BinDir to your user PATH (restart your terminal to pick it up)."
        }
    }

    Write-Host "Installed typo v$Version ($Target) to $ReleaseDest"
    Write-Host "Launcher shim: $ShimPath"
    Write-Host "Run 'typo update --self' anytime to upgrade."
} finally {
    if (Test-Path -LiteralPath $TmpDir) {
        Remove-Item -LiteralPath $TmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
