# Verify an extracted Windows bundle from a different working directory.
param([Parameter(Mandatory)][string]$Bundle)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath $Bundle).Path
$driver = (Get-Item -LiteralPath (Join-Path $root 'driver/asctrl-agent.exe')).FullName
$testRoot = New-Item -ItemType Directory -Force -Path (Join-Path $PSScriptRoot 'out')
$fixture = New-Item -ItemType Directory -Path (Join-Path $testRoot.FullName ('portable-' + [guid]::NewGuid()))
$addressFile = Join-Path $fixture.FullName 'local.json'
$settings = @{
    ASCTRL_LOCAL_FILE = $addressFile
    ASCTRL_ACTION_LOG = Join-Path $fixture.FullName 'actions.log'
    ASCTRL_SKILLS_FILE = Join-Path $fixture.FullName 'skills.json'
    ASCTRL_BROWSER_PIPE = 'asctrl-portable-' + [guid]::NewGuid()
    ASCTRL_DRIVER_EXE = $null
    RELAY_URL = $null
    ASCTRL_RELAY_URL = $null
    RELAY_TOKEN = $null
    ASCTRL_TOOLS = $null
}
$original = @{}
$started = Get-Date
Push-Location $fixture.FullName
try {
    foreach ($name in $settings.Keys) {
        $original[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
        if ($null -eq $settings[$name]) { Remove-Item -LiteralPath "Env:$name" -ErrorAction SilentlyContinue }
        else { [Environment]::SetEnvironmentVariable($name, $settings[$name], 'Process') }
    }
    $requests = @(
        '{"op":"list"}'
        '{"op":"call","name":"connect"}'
        '{"op":"call","name":"exec","arguments":{"script":"return 6 * 7","learn":false}}'
        '{"op":"call","name":"act","arguments":{"do":"disconnect"}}'
    )
    $node = Join-Path $root 'runtime/node.exe'
    $bridge = Join-Path $root 'src/console/jsonl.ts'
    $replies = @($requests | & $node $bridge 2> bridge.log | ForEach-Object { ConvertFrom-Json $_ })
    if ($LASTEXITCODE -ne 0 -or $replies.Count -ne 4 -or $replies.Where({ !$_.ok }).Count -ne 0) {
        throw "Portable bridge failed. See $($fixture.FullName)"
    }
    if (($replies[0].tools.name | Sort-Object) -join ',' -ne 'act,connect,exec,query,resume') { throw 'Unexpected schemas' }
    if (($replies[1].result.content.text -join '') -notmatch 'directly') { throw 'Direct connection not confirmed' }
    if (($replies[2].result.content.text -join '') -notmatch '(?<!\d)42(?!\d)') { throw 'Unexpected program result' }
    $info = Get-Content -Raw -LiteralPath $addressFile | ConvertFrom-Json
    if ([IO.Path]::GetFullPath($info.exe) -ne $driver) { throw 'The controller launched a different driver' }
    Write-Output 'PASS: discovered five tools, started the bundled driver, connected locally, evaluated a program and disconnected.'
} finally {
    try {
        if (Test-Path -LiteralPath $addressFile) {
            $info = Get-Content -Raw -LiteralPath $addressFile | ConvertFrom-Json
            $process = Get-Process -Id $info.pid -ErrorAction SilentlyContinue
            if ($process -and $process.Path -eq $driver -and $process.StartTime -ge $started.AddSeconds(-1)) {
                $process.Kill()
                [void]$process.WaitForExit(5000)
            }
        }
    } finally {
        foreach ($name in $original.Keys) {
            if ($null -eq $original[$name]) { Remove-Item -LiteralPath "Env:$name" -ErrorAction SilentlyContinue }
            else { [Environment]::SetEnvironmentVariable($name, $original[$name], 'Process') }
        }
        Pop-Location
    }
}
