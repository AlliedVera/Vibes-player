# Builds the two downloads into .\dist: the portable exe and the installer.
# Needs Rust with the MSVC build tools, and Inno Setup 6 (winget install JRSoftware.InnoSetup).
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$iscc = "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe" |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 was not found.' }

# Keep the user folder out of the exe; crt-static is repeated because this replaces .cargo\config.toml's flags.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$sep = [char]0x1f
$env:CARGO_ENCODED_RUSTFLAGS = "-C${sep}target-feature=+crt-static${sep}--remap-path-prefix=$cargoHome=cargo${sep}--remap-path-prefix=$PSScriptRoot=vibes"
try { cargo build --release --locked } finally { Remove-Item Env:CARGO_ENCODED_RUSTFLAGS }
if ($LASTEXITCODE) { throw 'The build failed.' }

New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\release\vibes.exe "dist\Vibes-$version-portable.exe" -Force
& $iscc /Qp "/DAppVersion=$version" installer\vibes.iss
if ($LASTEXITCODE) { throw 'The installer could not be built.' }
Get-ChildItem dist\*.exe | Get-FileHash | Format-Table Hash, @{ n = 'File'; e = { Split-Path $_.Path -Leaf } } -AutoSize