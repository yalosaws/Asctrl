# Release already-saved files owned by this benchmark. Other open documents stay in their application.
param([Parameter(Mandatory)][string]$Fixture)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath $Fixture).Path
if ((Split-Path $root -Parent) -ne [IO.Path]::GetTempPath().TrimEnd('\') -or
    (Split-Path $root -Leaf) -notlike 'asctrl-p0-*' -or
    !(Test-Path -LiteralPath (Join-Path $root '.asctrl-test-owner'))) { throw 'Expected an owned P0 fixture' }
$prefix = $root.TrimEnd('\') + '\'
foreach ($app in 'Word','Excel','PowerPoint') {
    try { $instance = [Runtime.InteropServices.Marshal]::GetActiveObject("$app.Application") } catch { continue }
    $items = switch ($app) {
        'Word' { ,$instance.Documents }
        'Excel' { ,$instance.Workbooks }
        'PowerPoint' { ,$instance.Presentations }
    }
    for ($i = $items.Count; $i -ge 1; $i--) {
        $item = $items.Item($i)
        $full = [string]$item.FullName
        if (!$item.Saved -or !$full.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) { continue }
        if ($app -eq 'PowerPoint') { $item.Close() } else { $item.Close(0) }
    }
}
