# AGY Statusline one-line installer & uninstaller for Windows (PowerShell 5.1+ / 7+).
#
# Install / upgrade:
#   irm https://raw.githubusercontent.com/BlueOcean223/agy-statusline/main/install.ps1 | iex
# Uninstall:
#   $env:AGY_STATUSLINE_ACTION='uninstall'; irm https://raw.githubusercontent.com/BlueOcean223/agy-statusline/main/install.ps1 | iex
#
# Optional environment variables (cleared automatically after reading):
#   AGY_STATUSLINE_ACTION     'install' (default) or 'uninstall'
#   AGY_STATUSLINE_VERSION    Specific release tag (e.g. 'v0.5.5')
#   AGY_STATUSLINE_PURGE_DATA '1' to also remove plugin_data on uninstall
#   AGY_STATUSLINE_BASE_URL   Override release download base URL (mirrors or local tests)
#   AGY_STATUSLINE_DIR        Override plugin install directory
#   AGY_STATUSLINE_DATA_DIR   Override plugin data directory
#
# Design rules for piped PowerShell 5.1 ("irm ... | iex"):
# - ASCII only: PowerShell 5.1 decodes UTF-8 without BOM as Windows-1252.
# - No "exit": running under "iex" would close the user's PowerShell window; use "return" inside & { ... }.

& {
  $ErrorActionPreference = 'Stop'
  $ProgressPreference = 'SilentlyContinue'

  $repo = 'BlueOcean223/agy-statusline'
  $action = if ($env:AGY_STATUSLINE_ACTION) { $env:AGY_STATUSLINE_ACTION } else { 'install' }
  $version = if ($env:AGY_STATUSLINE_VERSION) { $env:AGY_STATUSLINE_VERSION } else { '' }
  $purgeData = if ($env:AGY_STATUSLINE_PURGE_DATA) { $env:AGY_STATUSLINE_PURGE_DATA } else { '' }
  $baseUrlOverride = if ($env:AGY_STATUSLINE_BASE_URL) { $env:AGY_STATUSLINE_BASE_URL } else { '' }
  $dirOverride = if ($env:AGY_STATUSLINE_DIR) { $env:AGY_STATUSLINE_DIR } else { '' }
  $dataDirOverride = if ($env:AGY_STATUSLINE_DATA_DIR) { $env:AGY_STATUSLINE_DATA_DIR } else { '' }

  foreach ($k in 'AGY_STATUSLINE_ACTION', 'AGY_STATUSLINE_VERSION', 'AGY_STATUSLINE_PURGE_DATA') {
    Remove-Item -Path ("Env:$k") -ErrorAction SilentlyContinue
  }

  if ($action -ne 'install' -and $action -ne 'uninstall') {
    Write-Host "  Error: AGY_STATUSLINE_ACTION must be 'install' or 'uninstall'." -ForegroundColor Red
    return
  }

  if ($env:OS -ne 'Windows_NT') {
    Write-Host '  This script is for Windows only. On macOS, run install.sh from the README.' -ForegroundColor Yellow
    return
  }

  $pluginDir = if ($dirOverride) { $dirOverride } else { Join-Path $env:USERPROFILE '.gemini\config\plugins\agy-statusline' }
  $dataDir = if ($dataDirOverride) { $dataDirOverride } else { Join-Path $env:USERPROFILE '.gemini\antigravity\plugin_data\agy-statusline' }

  function Test-IsDevOrLink([string]$PathToCheck) {
    if (-not (Test-Path -LiteralPath $PathToCheck)) { return $false }
    try {
      $item = Get-Item -LiteralPath $PathToCheck -Force
      if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) { return $true }
    } catch {}
    if (Test-Path -LiteralPath (Join-Path $PathToCheck '.git')) { return $true }
    return $false
  }

  function Test-IsInteractive {
    try {
      return [Environment]::UserInteractive -and (-not [Console]::IsInputRedirected)
    } catch {
      return $false
    }
  }

  # ---- Uninstall ----
  if ($action -eq 'uninstall') {
    Write-Host 'Uninstalling AGY Statusline...'
    if (Test-IsDevOrLink $pluginDir) {
      Write-Host ("  Refusing to remove dev checkout or symlink: " + $pluginDir) -ForegroundColor Red
      return
    }
    if (Test-Path -LiteralPath $pluginDir) {
      # Removing plugin.json first lets Antigravity stop the running sidecar within ~1s.
      $manifest = Join-Path $pluginDir 'plugin.json'
      if (Test-Path -LiteralPath $manifest) {
        Remove-Item -LiteralPath $manifest -Force -ErrorAction SilentlyContinue
      }
      $removed = $false
      for ($i = 0; $i -lt 12; $i++) {
        try {
          Remove-Item -LiteralPath $pluginDir -Recurse -Force -ErrorAction Stop
          $removed = $true
          break
        } catch {
          Start-Sleep -Milliseconds 500
        }
      }
      if ($removed) {
        Write-Host ("  [ok] Removed plugin directory: " + $pluginDir) -ForegroundColor Green
      } else {
        Write-Host ("  [warn] Plugin manifest removed, but some files are still locked: " + $pluginDir) -ForegroundColor Yellow
        Write-Host '         Close Antigravity and delete that folder manually.'
      }
    } else {
      Write-Host ("  Plugin directory not found: " + $pluginDir)
    }

    if (Test-Path -LiteralPath $dataDir) {
      $doPurge = ($purgeData -eq '1')
      if (-not $doPurge -and (Test-IsInteractive)) {
        $ans = Read-Host ("  Also remove config and usage history at " + $dataDir + "? [y/N]")
        if ($ans -match '^(y|yes)$') { $doPurge = $true }
      }
      if ($doPurge) {
        Remove-Item -LiteralPath $dataDir -Recurse -Force -ErrorAction SilentlyContinue
        Write-Host ("  [ok] Removed data directory: " + $dataDir) -ForegroundColor Green
      } else {
        Write-Host ("  Kept config and usage history: " + $dataDir)
      }
    }
    Write-Host 'Uninstall complete.'
    return
  }

  # ---- Install / Upgrade ----
  if (Test-IsDevOrLink $pluginDir) {
    Write-Host ("  Refusing to overwrite dev checkout or symlink: " + $pluginDir) -ForegroundColor Red
    return
  }

  try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
  } catch {}

  $tag = ''
  if ($version) {
    $tag = if ($version.StartsWith('v')) { $version } else { 'v' + $version }
  } else {
    Write-Host 'Checking latest AGY Statusline release...'
    $latestUrl = "https://github.com/$repo/releases/latest"
    try {
      $req = [Net.HttpWebRequest]::Create($latestUrl)
      $req.Method = 'HEAD'
      $req.AllowAutoRedirect = $false
      $req.Timeout = 15000
      $req.UserAgent = 'agy-statusline-installer'
      $resp = $req.GetResponse()
      try {
        $loc = $resp.Headers['Location']
        if ($loc -match '/releases/tag/(v[^/?#]+)') { $tag = $Matches[1] }
      } finally {
        $resp.Close()
      }
    } catch [Net.WebException] {
      if ($_.Exception.Response) {
        try {
          $loc = $_.Exception.Response.Headers['Location']
          if ($loc -match '/releases/tag/(v[^/?#]+)') { $tag = $Matches[1] }
        } catch {}
      }
    } catch {}

    if (-not $tag) {
      try {
        $api = Invoke-RestMethod -Uri ("https://api.github.com/repos/$repo/releases/latest") -Headers @{ 'User-Agent' = 'agy-statusline-installer'; 'Accept' = 'application/vnd.github+json' } -TimeoutSec 20 -UseBasicParsing
        if ($api.tag_name) { $tag = [string]$api.tag_name }
      } catch {}
    }
  }

  if ($tag -notmatch '^v\d+\.\d+\.\d+([.-][0-9A-Za-z.-]+)?$') {
    Write-Host ("  Error: Could not resolve a valid release tag (" + $tag + ").") -ForegroundColor Red
    Write-Host ("  Check network/proxy settings or download manually from https://github.com/$repo/releases/latest")
    return
  }

  $asset = "agy-statusline-$tag-windows-x64.zip"
  $baseUrl = if ($baseUrlOverride) { $baseUrlOverride.TrimEnd('/') } else { "https://github.com/$repo/releases/download/$tag" }

  $tmp = Join-Path ([IO.Path]::GetTempPath()) ('agy-statusline-install-' + [Guid]::NewGuid().ToString('N').Substring(0, 8))
  New-Item -ItemType Directory -Path $tmp -Force | Out-Null

  try {
    $sumsFile = Join-Path $tmp 'SHA256SUMS'
    $zipFile = Join-Path $tmp $asset
    Write-Host ("Downloading AGY Statusline " + $tag + " (Windows x64)...")
    Invoke-WebRequest -Uri ($baseUrl + '/SHA256SUMS') -OutFile $sumsFile -UseBasicParsing -TimeoutSec 60
    Invoke-WebRequest -Uri ($baseUrl + '/' + $asset) -OutFile $zipFile -UseBasicParsing -TimeoutSec 180

    $expectedHash = ''
    foreach ($line in (Get-Content -LiteralPath $sumsFile)) {
      if ($line -match '^\s*([0-9a-fA-F]{64})\s+\*?(.+?)\s*$') {
        if ($Matches[2] -eq $asset) {
          $expectedHash = $Matches[1].ToLowerInvariant()
          break
        }
      }
    }
    if (-not $expectedHash) {
      throw ("SHA256SUMS does not contain an entry for " + $asset)
    }

    $gotHash = (Get-FileHash -LiteralPath $zipFile -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($gotHash -ne $expectedHash) {
      throw ("SHA256 mismatch (expected " + $expectedHash + ", got " + $gotHash + ")")
    }
    Write-Host '  [ok] SHA256 verified' -ForegroundColor Green

    $extractDir = Join-Path $tmp 'extract'
    Expand-Archive -LiteralPath $zipFile -DestinationPath $extractDir -Force
    $srcRoot = Join-Path $extractDir 'agy-statusline'
    if (-not (Test-Path -LiteralPath (Join-Path $srcRoot 'bin\agy-statusline.exe')) -or -not (Test-Path -LiteralPath (Join-Path $srcRoot 'plugin.json'))) {
      throw 'Invalid archive structure: missing bin\agy-statusline.exe or plugin.json'
    }

    New-Item -ItemType Directory -Path $pluginDir -Force | Out-Null

    # Copy extracted files into pluginDir, renaming a running exe to .exe.old first.
    $srcFiles = Get-ChildItem -LiteralPath $srcRoot -Recurse -File
    foreach ($f in $srcFiles) {
      $rel = $f.FullName.Substring($srcRoot.Length).TrimStart('\', '/')
      $dst = Join-Path $pluginDir $rel
      $dstParent = Split-Path -Path $dst -Parent
      if (-not (Test-Path -LiteralPath $dstParent)) {
        New-Item -ItemType Directory -Path $dstParent -Force | Out-Null
      }
      if ($rel -ieq 'bin\agy-statusline.exe' -or $rel -ieq 'bin/agy-statusline.exe') {
        $oldBin = $dst + '.old'
        $movedOld = $false
        if (Test-Path -LiteralPath $oldBin) {
          Remove-Item -LiteralPath $oldBin -Force -ErrorAction SilentlyContinue
        }
        if (Test-Path -LiteralPath $dst) {
          Move-Item -LiteralPath $dst -Destination $oldBin -Force
          $movedOld = $true
        }
        try {
          Copy-Item -LiteralPath $f.FullName -Destination $dst -Force
        } catch {
          if ($movedOld -and (Test-Path -LiteralPath $oldBin)) {
            Move-Item -LiteralPath $oldBin -Destination $dst -Force -ErrorAction SilentlyContinue
          }
          throw
        }
      } else {
        Copy-Item -LiteralPath $f.FullName -Destination $dst -Force
      }
    }

    Write-Host ("  [ok] Installed AGY Statusline " + $tag + " to: " + $pluginDir) -ForegroundColor Green
    Write-Host ''
    Write-Host 'Done! Antigravity loads the plugin automatically -- open Statusline from the top-right toolbar or Plugins menu.'
    Write-Host 'To uninstall later, run:'
    Write-Host ("  `$env:AGY_STATUSLINE_ACTION='uninstall'; irm https://raw.githubusercontent.com/$repo/main/install.ps1 | iex")
  } catch {
    Write-Host ("  Install failed: " + $_.Exception.Message) -ForegroundColor Red
    Write-Host ("  You can also download manually from https://github.com/$repo/releases/latest")
  } finally {
    Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
  }
}
