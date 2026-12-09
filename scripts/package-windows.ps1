# Builds the Windows x64 release archive and its SHA-256 checksum.
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$target = 'x86_64-pc-windows-msvc'
$targetDir = Join-Path $root 'target'
$exe = Join-Path $targetDir "$target/release/flower.exe"
$dist = Join-Path $targetDir 'dist'
$savedRustFlags = $env:CARGO_ENCODED_RUSTFLAGS

Push-Location $root
try {
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
    $rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $HOME '.rustup' }
    $cargoHome = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($cargoHome)
    $rustupHome = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($rustupHome)

    # Rust includes source paths in panic messages. The MSVC linker can also
    # include an absolute PDB path even when the archive excludes the PDB.
    $env:CARGO_ENCODED_RUSTFLAGS = @(
        "--remap-path-prefix=$root=/flower"
        "--remap-path-prefix=$cargoHome=/cargo"
        "--remap-path-prefix=$rustupHome=/rustup"
        '-Clink-arg=/PDBALTPATH:%_PDB%'
    ) -join [char]0x1f
    cargo build --release --locked --target $target --target-dir $targetDir
    if ($LASTEXITCODE -ne 0) { throw 'Flower release build failed.' }
}
finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $savedRustFlags
    Pop-Location
}

$banner = & $exe --version
if ($LASTEXITCODE -ne 0 -or $banner -cnotmatch '^Flower (?<version>\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)$') {
    throw 'The release executable did not report a Flower version.'
}
$version = $Matches['version']
$name = "flower-v$version-windows-x64.zip"
$archive = Join-Path $dist $name
$checksum = "$archive.sha256"

New-Item -ItemType Directory -Path $dist -Force | Out-Null
Compress-Archive -LiteralPath $exe, (Join-Path $root 'LICENSE.md') `
    -DestinationPath $archive -CompressionLevel Optimal -Force
$hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $archive).Hash.ToLowerInvariant()
Set-Content -LiteralPath $checksum -Value "$hash  $name" -Encoding ascii
Get-Item -LiteralPath $archive, $checksum
