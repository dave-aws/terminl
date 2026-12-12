<#
.SYNOPSIS
  Downloads Microsoft's ConPTY (conpty.dll + OpenConsole.exe) into vendor/conpty.

.DESCRIPTION
  portable-pty prefers a conpty.dll next to the executable over the copy built
  into Windows. The current release is about 8x faster than the inbox one
  (spike S1: 52 vs 6 MiB/s). The package version and SHA-256 are pinned;
  update both together.
#>
$ErrorActionPreference = 'Stop'

$Version = '1.25.261109001'
$Sha256  = '3d77f535df848e44225c2a8912ac844fecb23f3057732b639f3034b587496f09'
$Url     = "https://api.nuget.org/v3-flatcontainer/microsoft.windows.console.conpty/$Version/microsoft.windows.console.conpty.$Version.nupkg"

$Root = Split-Path -Parent $PSScriptRoot
$Dest = Join-Path $Root 'vendor\conpty'
$Stamp = Join-Path $Dest 'VERSION'

# Exact subject of Microsoft's code-signing certificate.
$MicrosoftSubject = 'CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US'
$Files = 'conpty.dll', 'OpenConsole.exe'

function Test-Signed([string]$Path) {
    $sig = Get-AuthenticodeSignature $Path
    return $sig.Status -eq 'Valid' -and $sig.SignerCertificate.Subject -eq $MicrosoftSubject
}

if ((Test-Path $Stamp) -and ((Get-Content $Stamp -Raw).Trim() -eq $Version) -and
    -not ($Files | Where-Object { -not (Test-Path (Join-Path $Dest $_)) -or -not (Test-Signed (Join-Path $Dest $_)) })) {
    Write-Host "ConPTY $Version already present and signed in $Dest"
    exit 0
}

$Tmp = Join-Path ([IO.Path]::GetTempPath()) ("terminl-conpty-" + [Guid]::NewGuid())
New-Item -ItemType Directory -Force $Tmp | Out-Null
try {
    $Pkg = Join-Path $Tmp 'pkg.zip'
    Invoke-WebRequest -Uri $Url -OutFile $Pkg -UseBasicParsing
    $Actual = (Get-FileHash $Pkg -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($Actual -ne $Sha256) { throw "SHA-256 mismatch for ConPTY $Version`: expected $Sha256, got $Actual" }

    Expand-Archive $Pkg -DestinationPath (Join-Path $Tmp 'x')
    New-Item -ItemType Directory -Force $Dest | Out-Null
    Copy-Item (Join-Path $Tmp 'x\runtimes\win-x64\native\conpty.dll') $Dest -Force
    Copy-Item (Join-Path $Tmp 'x\build\native\runtimes\x64\OpenConsole.exe') $Dest -Force

    foreach ($f in $Files) {
        if (-not (Test-Signed (Join-Path $Dest $f))) {
            Remove-Item (Join-Path $Dest $f) -Force
            throw "$f is not validly signed by Microsoft"
        }
    }
    Set-Content $Stamp $Version
    Write-Host "Installed ConPTY $Version into $Dest"
}
finally {
    Remove-Item -Recurse -Force $Tmp -ErrorAction SilentlyContinue
}
