# Build on Windows x64 with Node 24+, Rust, and the Visual Studio C++ build tools.
[CmdletBinding()]
param([switch]$UseExistingBuild)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$node = (Get-Command node.exe).Source
$arch = & $node -p 'process.arch'
if ($arch -ne 'x64') { throw 'The Windows portable distribution requires x64 Node.' }
if ([version](& $node -p 'process.versions.node') -lt [version]'24.5.0') { throw 'Use Node.js 24.5 or newer.' }
$version = (Get-Content (Join-Path $root 'package.json') -Raw | ConvertFrom-Json).version
$output = Join-Path $root "dist/release/$version"
$stage = Join-Path ([IO.Path]::GetTempPath()) ('asctrl-package-' + [guid]::NewGuid())
New-Item -ItemType Directory -Path $stage | Out-Null
try {
    if (!$UseExistingBuild) {
        Push-Location (Join-Path $root 'agent-app')
        try {
            & npm.cmd ci
            if ($LASTEXITCODE) { throw 'Driver dependency installation failed' }
            & npm.cmd run tauri -- build --bundles nsis
            if ($LASTEXITCODE) { throw 'Driver build failed' }
        } finally { Pop-Location }
    }
    $release = if ($env:CARGO_TARGET_DIR) { Join-Path $env:CARGO_TARGET_DIR 'release' } else { Join-Path $root 'agent-app/src-tauri/target/release' }
    $installer = Get-Item (Join-Path $release "bundle/nsis/Asctrl_${version}_x64-setup.exe")
    $driver = Get-Item (Join-Path $release 'asctrl-agent.exe')
    # The controller and relay as JavaScript too (dist/), for Node versions that can't run the TypeScript source
    Push-Location $root
    try {
        & npm.cmd run build
        if ($LASTEXITCODE) { throw 'Controller build failed' }
    } finally { Pop-Location }
    $files = 'package.json','package-lock.json','README.md','README.zh-CN.md','LICENSE','src','browser-extension','dist'
    foreach ($file in $files) {
        if ($file -eq 'dist') {
            $built = New-Item -ItemType Directory -Path (Join-Path $stage 'dist')
            foreach ($part in 'console','relay','shared') { Copy-Item -LiteralPath (Join-Path $root ('dist/' + $part)) -Destination $built.FullName -Recurse }
        } else {
            Copy-Item -LiteralPath (Join-Path $root $file) -Destination $stage -Recurse
        }
    }
    $docs = New-Item -ItemType Directory -Path (Join-Path $stage 'docs')
    foreach ($doc in @('benchmarks.md')) {
        Copy-Item -LiteralPath (Join-Path $root ('docs/' + $doc)) -Destination $docs.FullName
    }
    Copy-Item -LiteralPath (Join-Path $root 'docs/images') -Destination $docs.FullName -Recurse
    $iconTarget = New-Item -ItemType Directory -Path (Join-Path $stage 'agent-app/src-tauri') -Force
    Copy-Item -LiteralPath (Join-Path $root 'agent-app/src-tauri/icons') -Destination $iconTarget.FullName -Recurse
    $artifacts = New-Item -ItemType Directory -Path (Join-Path $stage 'artifacts')
    $sourceFiles = ($files | Where-Object { $_ -ne 'dist' }) + @(
        '.gitignore','.mcp.json','tsconfig.json','tsconfig.build.json','docs/benchmarks.md','docs/images',
        'scripts/package.ps1','scripts/driver-notices.mjs','scripts/notices',
        'agent-app/.gitignore','agent-app/package.json','agent-app/package-lock.json','agent-app/tsconfig.json',
        'agent-app/index.html','agent-app/vite.config.ts','agent-app/scripts','agent-app/src',
        'agent-app/src-tauri/.gitignore','agent-app/src-tauri/Cargo.toml','agent-app/src-tauri/Cargo.lock',
        'agent-app/src-tauri/tauri.conf.json','agent-app/src-tauri/build.rs','agent-app/src-tauri/app-icon.png',
        'agent-app/src-tauri/src','agent-app/src-tauri/icons','agent-app/src-tauri/capabilities',
        'test/p0','test/fx','test/web'
    )
    $sourceFiles += Get-ChildItem -LiteralPath (Join-Path $root 'test') -File |
        Where-Object { $_.Extension -in '.ts','.mjs','.ps1' } | Sort-Object Name | ForEach-Object { 'test/' + $_.Name }
    & tar.exe -acf (Join-Path $artifacts.FullName "asctrl-$version-source.zip") -C $root @sourceFiles
    if ($LASTEXITCODE) { throw 'Source archive failed' }
    $serverArchive = Join-Path $artifacts.FullName "asctrl-$version-server.tar.gz"
    & tar.exe -czf $serverArchive -C $stage @files 'agent-app' 'docs'
    if ($LASTEXITCODE) { throw 'Server archive failed' }

    $notices = Join-Path $docs.FullName 'driver-notices'
    & $node (Join-Path $PSScriptRoot 'driver-notices.mjs') $notices
    if ($LASTEXITCODE) { throw 'Driver third-party notice generation failed' }
    & tar.exe -acf (Join-Path $artifacts.FullName "asctrl-$version-driver-notices.zip") -C $docs.FullName 'driver-notices'
    if ($LASTEXITCODE) { throw 'Driver notice archive failed' }

    Push-Location $stage
    try {
        & npm.cmd ci --omit=dev --ignore-scripts --no-audit --no-fund
        if ($LASTEXITCODE) { throw 'Controller dependency installation failed' }
    } finally { Pop-Location }
    $runtime = New-Item -ItemType Directory -Path (Join-Path $stage 'runtime')
    Copy-Item -LiteralPath $node,(Join-Path (Split-Path $node) 'LICENSE') -Destination $runtime.FullName
    $driverDir = New-Item -ItemType Directory -Path (Join-Path $stage 'driver')
    Copy-Item -LiteralPath $driver.FullName -Destination $driverDir.FullName
    $portable = Join-Path $artifacts.FullName "asctrl-$version-windows-x64.zip"
    & tar.exe -acf $portable -C $stage @files 'agent-app' 'docs' 'driver' 'runtime' 'node_modules'
    if ($LASTEXITCODE) { throw 'Portable archive failed' }
    Copy-Item -LiteralPath $installer.FullName -Destination $artifacts.FullName
    $hashes = Get-ChildItem -LiteralPath $artifacts.FullName -File | Sort-Object Name | ForEach-Object {
        (Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash.ToLowerInvariant() + '  ' + $_.Name
    }
    Set-Content -LiteralPath (Join-Path $artifacts.FullName 'SHA256SUMS') -Value $hashes -Encoding ascii
    New-Item -ItemType Directory -Force -Path $output | Out-Null
    Get-ChildItem -LiteralPath $artifacts.FullName -File | Copy-Item -Destination $output -Force
    Write-Output $output
} finally {
    $resolved = (Resolve-Path -LiteralPath $stage).Path
    if ((Split-Path $resolved) -eq ([IO.Path]::GetTempPath().TrimEnd('\')) -and (Split-Path $resolved -Leaf) -match '^asctrl-package-[0-9a-f-]{36}$') {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}
