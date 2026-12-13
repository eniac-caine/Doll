# Installs Doll on Windows. In PowerShell:
#
#   irm https://raw.githubusercontent.com/eniac-caine/Doll/main/install.ps1 | iex
#
# It downloads the `doll` command for this computer from the newest GitHub release,
# checks it against its published SHA-256 checksum, puts it in %USERPROFILE%\.doll\bin
# and adds that folder to your PATH. Nothing else changes, and it needs no administrator.
#
# Settings, all optional (set them first, such as  $env:DOLL_VERSION = "0.6.0"):
#   DOLL_VERSION          install this version instead of the newest
#   DOLL_INSTALL          install into this folder's bin instead of %USERPROFILE%\.doll\bin
#   DOLL_NO_MODIFY_PATH   set to 1 to leave PATH alone
#   DOLL_NO_VSCODE        set to 1 not to add the Doll extension to VS Code
#   DOLL_TARGET, DOLL_DOWNLOAD_BASE   pick the build and where it comes from (for testing)
#   DOLL_VSCODE_BASE      where the VS Code extension comes from (for testing)

function Install-Doll {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    $repo = 'eniac-caine/Doll'

    # ----- which build -----
    $target = $env:DOLL_TARGET
    if (-not $target) {
        $arch = $env:PROCESSOR_ARCHITEW6432
        if (-not $arch) { $arch = $env:PROCESSOR_ARCHITECTURE }
        switch ($arch) {
            'AMD64' { $target = 'x86_64-pc-windows-msvc' }
            'ARM64' { $target = 'aarch64-pc-windows-msvc' }
            default { throw "doll install: there is no Doll for $arch processors yet." }
        }
    }

    $home_ = if ($env:DOLL_INSTALL) { $env:DOLL_INSTALL } else { Join-Path $env:USERPROFILE '.doll' }
    $bin = Join-Path $home_ 'bin'
    $asset = "doll-$target.zip"
    if ($env:DOLL_DOWNLOAD_BASE) {
        $base = $env:DOLL_DOWNLOAD_BASE
    } elseif ($env:DOLL_VERSION) {
        $base = "https://github.com/$repo/releases/download/v$($env:DOLL_VERSION.TrimStart('v'))"
    } else {
        $base = "https://github.com/$repo/releases/latest/download"
    }

    Write-Host ''
    Write-Host "  installing doll for $target ..."

    # Older Windows PowerShell needs to be told to use TLS 1.2 for GitHub.
    try {
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    } catch { }

    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("doll-install-" + [Guid]::NewGuid())
    New-Item -ItemType Directory -Path $tmp | Out-Null
    try {
        $zip = Join-Path $tmp $asset
        try {
            Invoke-WebRequest -UseBasicParsing -Uri "$base/$asset" -OutFile $zip
            Invoke-WebRequest -UseBasicParsing -Uri "$base/$asset.sha256" -OutFile "$zip.sha256"
        } catch {
            throw "doll install: couldn't download $base/$asset. Check your connection, or see https://github.com/$repo/releases."
        }
        $expected = ((Get-Content "$zip.sha256" -Raw).Trim() -split '\s+')[0].ToLowerInvariant()
        $actual = (Get-FileHash -Algorithm SHA256 -Path $zip).Hash.ToLowerInvariant()
        if ($expected -ne $actual) {
            throw "doll install: the download doesn't match its checksum, so it wasn't installed. Please try again."
        }
        Write-Host "  checksum checks out (sha-256 $actual)"

        $unpacked = Join-Path $tmp 'unpacked'
        Expand-Archive -Path $zip -DestinationPath $unpacked -Force
        $exe = Join-Path $unpacked 'doll.exe'
        if (-not (Test-Path $exe)) { throw "doll install: the download doesn't contain doll.exe." }

        New-Item -ItemType Directory -Force -Path $bin | Out-Null
        $installed = Join-Path $bin 'doll.exe'
        # A running doll.exe can't be overwritten, but it can be moved aside.
        if (Test-Path $installed) {
            $old = "$installed.old"
            if (Test-Path $old) { Remove-Item -Force $old -ErrorAction SilentlyContinue }
            Move-Item -Force $installed $old
        }
        Move-Item -Force $exe $installed
        # The old copy goes too, unless it is still running.
        Remove-Item -Force "$installed.old" -ErrorAction SilentlyContinue
        Write-Host "  installed $installed"

        # ----- VS Code: add the Doll extension if VS Code is here -----
        # The extension has its own releases; `vscode-latest` always holds the newest.
        if ($env:DOLL_NO_VSCODE -ne '1' -and (Get-Command code -ErrorAction SilentlyContinue)) {
            $vbase = if ($env:DOLL_VSCODE_BASE) { $env:DOLL_VSCODE_BASE } else { "https://github.com/$repo/releases/download/vscode-latest" }
            $added = $false
            try {
                $vsix = Join-Path $tmp 'doll-vscode.vsix'
                Invoke-WebRequest -UseBasicParsing -Uri "$vbase/doll-vscode.vsix" -OutFile $vsix
                Invoke-WebRequest -UseBasicParsing -Uri "$vbase/doll-vscode.vsix.sha256" -OutFile "$vsix.sha256"
                $want = ((Get-Content "$vsix.sha256" -Raw).Trim() -split '\s+')[0].ToLowerInvariant()
                $got = (Get-FileHash -Algorithm SHA256 -Path $vsix).Hash.ToLowerInvariant()
                if ($want -eq $got) {
                    & code --install-extension $vsix --force *> $null
                    $added = ($LASTEXITCODE -eq 0)
                }
            } catch { }
            if ($added) {
                Write-Host "  added the Doll extension to VS Code"
            } else {
                Write-Host "  couldn't add the VS Code extension this time (doll works fine without it)"
            }
        }
    } finally {
        Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
    }

    # ----- PATH -----
    $onPath = ($env:Path -split ';') -contains $bin
    if ($env:DOLL_NO_MODIFY_PATH -ne '1') {
        $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
        $parts = if ($userPath) { $userPath -split ';' | Where-Object { $_ } } else { @() }
        if ($parts -notcontains $bin) {
            [Environment]::SetEnvironmentVariable('Path', (@($bin) + $parts) -join ';', 'User')
            Write-Host "  added $bin to your PATH"
        }
        if (-not $onPath) {
            $env:Path = "$bin;$env:Path"
            $onPath = $true
        }
    }

    & (Join-Path $bin 'doll.exe') welcome

    if (-not $onPath) {
        Write-Host "  one more thing: this window can't see doll yet. run this once (new windows already can):"
        Write-Host ''
        Write-Host "    `$env:Path = `"$bin;`$env:Path`""
        Write-Host ''
    }
}

Install-Doll
