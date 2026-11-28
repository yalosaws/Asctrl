# Read the slide order, title placeholders and bullet formatting without opening PowerPoint.
param([Parameter(Mandatory)][string]$Path)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
Add-Type -AssemblyName System.IO.Compression
$stream = [IO.File]::Open($Path, 'Open', 'Read', 'ReadWrite')
$zip = [IO.Compression.ZipArchive]::new($stream, 'Read')
$parts = @{}

function Read-Part($name) {
    if (!$parts.ContainsKey($name)) {
        $entry = $zip.GetEntry($name)
        if (!$entry) { throw "Missing presentation part $name" }
        $inputStream = $entry.Open()
        try {
            $doc = [xml]::new()
            $doc.XmlResolver = $null
            $doc.Load($inputStream)
            $parts[$name] = $doc
        } finally { $inputStream.Dispose() }
    }
    return $parts[$name]
}

function Related-Part($name, $type, $id) {
    $slash = $name.LastIndexOf('/') + 1
    $rels = Read-Part ($name.Substring(0, $slash) + '_rels/' + $name.Substring($slash) + '.rels')
    foreach ($rel in $rels.DocumentElement.ChildNodes) {
        if ($rel.Type -like "*/$type" -and (!$id -or $rel.Id -eq $id) -and $rel.TargetMode -ne 'External') {
            $base = [uri]("https://fixture.invalid/" + $name)
            return [uri]::UnescapeDataString([uri]::new($base, $rel.Target).AbsolutePath.TrimStart('/'))
        }
    }
    throw "Missing $type relationship in $name"
}

function Placeholder($shape) { $shape.SelectSingleNode("./*[local-name()='nvSpPr']/*[local-name()='nvPr']/*[local-name()='ph']") }
function Text-Of($node) {
    (($node.SelectNodes(".//*[local-name()='t']") | ForEach-Object InnerText) -join '').Trim()
}

function Is-Bullet($para, $shape, $layoutShape, $master, $body) {
    $prop = $para.SelectSingleNode("./*[local-name()='pPr']")
    $level = 1
    if ($prop) { $level += [int]$prop.GetAttribute('lvl') }
    $style = if ($body) { 'bodyStyle' } else { 'otherStyle' }
    $properties = @($prop)
    foreach ($source in @($shape, $layoutShape)) {
        if ($source) { $properties += $source.SelectSingleNode(".//*[local-name()='lstStyle']/*[local-name()='lvl${level}pPr']") }
    }
    $properties += $master.SelectSingleNode("//*[local-name()='$style']/*[local-name()='lvl${level}pPr']")
    foreach ($item in $properties) {
        if (!$item) { continue }
        foreach ($child in $item.ChildNodes) {
            if ($child.LocalName -eq 'buNone') { return $false }
            if ($child.LocalName -in 'buChar','buAutoNum','buBlip') { return $true }
        }
    }
    return $false
}

try {
    $presentation = 'ppt/presentation.xml'
    $doc = Read-Part $presentation
    $slides = foreach ($s in $doc.SelectNodes("//*[local-name()='sldIdLst']/*[local-name()='sldId']")) {
        $id = ($s.Attributes | Where-Object { $_.LocalName -eq 'id' -and $_.NamespaceURI -like '*/relationships' }).Value
        $slide = Related-Part $presentation 'slide' $id
        $slideDoc = Read-Part $slide
        $layout = Related-Part $slide 'slideLayout' $null
        $layoutDoc = Read-Part $layout
        $master = Read-Part (Related-Part $layout 'slideMaster' $null)
        $title = ''
        $bullets = @()
        foreach ($shape in $slideDoc.SelectNodes("//*[local-name()='sp']")) {
            $ph = Placeholder $shape
            $layoutShape = $null
            $type = ''
            if ($ph) {
                $type = $ph.GetAttribute('type')
                foreach ($candidate in $layoutDoc.SelectNodes("//*[local-name()='sp']")) {
                    $lp = Placeholder $candidate
                    if ($lp -and $lp.GetAttribute('idx') -eq $ph.GetAttribute('idx')) {
                        $layoutShape = $candidate
                        if (!$type) { $type = $lp.GetAttribute('type') }
                        break
                    }
                }
                if (!$type) { $type = 'obj' }
            }
            if ($type -in 'title','ctrTitle') { $title = Text-Of $shape; continue }
            foreach ($paragraph in $shape.SelectNodes("./*[local-name()='txBody']/*[local-name()='p']")) {
                $value = Text-Of $paragraph
                if ($value -and (Is-Bullet $paragraph $shape $layoutShape $master ($type -in 'obj','body','subTitle'))) { $bullets += $value }
            }
        }
        [pscustomobject]@{ title = $title; bullets = $bullets }
    }
    ConvertTo-Json -InputObject @($slides) -Compress -Depth 4
} finally { $zip.Dispose(); $stream.Dispose() }
