# Prepara l'archivio da distribuire. Uso: pwsh -NoProfile -File pacchetto.ps1 [-SenzaCompilare]
param([switch]$SenzaCompilare)
$ErrorActionPreference = 'Stop'
$env:PATH = "$HOME\.cargo\bin;$env:PATH"
$root = 'C:\turbopdf'
if (!$SenzaCompilare) {
    & "$root\build.ps1" -Release -App
    if ($LASTEXITCODE) { exit 1 }
}
$meta = cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-msvc --manifest-path "$root\Cargo.toml" | ConvertFrom-Json -AsHashtable
$version = ($meta.packages | Where-Object { $_.name -eq 'turbopdf-app' }).version
$name = "turbopdf-$version-x64"
$out = "$root\dist\$name"
New-Item -ItemType Directory -Force $out | Out-Null

# solo ciò che finisce nel programma: niente dipendenze di compilazione o di prova
$byId = @{}; $meta.packages | ForEach-Object { $byId[$_.id] = $_ }
$node = @{}; $meta.resolve.nodes | ForEach-Object { $node[$_.id] = $_ }
$todo = [Collections.Generic.Queue[string]]::new(); $seen = @{}
$meta.packages | Where-Object { $_.name -in 'turbopdf-app', 'turbopdf-cli', 'turbopdf-worker' } | ForEach-Object { $todo.Enqueue($_.id) }
while ($todo.Count) {
    $id = $todo.Dequeue(); if ($seen[$id]) { continue }; $seen[$id] = $true
    foreach ($d in $node[$id].deps) { if ($d.dep_kinds | Where-Object { $null -eq $_.kind }) { $todo.Enqueue($d.pkg) } }
}
$packages = $seen.Keys | ForEach-Object { $byId[$_] } | Where-Object { $_.name -notlike 'turbopdf-*' } | Sort-Object { $_.name }
# AGPL e GPL non si possono collegare: meglio fermarsi qui che accorgersene dopo la pubblicazione
$bad = $packages | Where-Object { $_.license -match '(^|[ (])A?GPL' -and $_.license -notmatch ' OR ' }
if ($bad) { throw "Licenze non ammesse: $(($bad | ForEach-Object { "$($_.name) ($($_.license))" }) -join ', ')" }

$texts = [ordered]@{}
$list = foreach ($p in $packages) {
    $dir = Split-Path $p.manifest_path
    foreach ($f in Get-ChildItem -LiteralPath $dir -File | Where-Object { $_.Name -match '^(LICEN[CS]E|COPYING|NOTICE|UNLICENSE)' }) {
        $t = (Get-Content -LiteralPath $f.FullName -Raw)
        if ($t) { $t = $t.Trim(); if (!$texts.Contains($t)) { $texts[$t] = [Collections.Generic.List[string]]::new() }; $texts[$t].Add("$($p.name) $($p.version)") }
    }
    "{0} {1} - {2}" -f $p.name, $p.version, ($p.license ?? 'vedi testo')
}
$w = [Text.StringBuilder]::new()
[void]$w.AppendLine((Get-Content "$root\NOTICE" -Raw) + "`n" + (Get-Content "$root\LICENSE" -Raw) + "`n" + '=' * 78 + "`n")
[void]$w.AppendLine("turboPDF $version usa questi componenti di altri autori.`n`nPDFium (BSD-3-Clause e Apache-2.0) e, dentro PDFium:")
foreach ($f in Get-ChildItem "$root\third_party\pdfium" -Recurse -File | Where-Object { $_.Extension -ne '.dll' }) { [void]$w.AppendLine("  $($f.Name)") }
[void]$w.AppendLine("`n" + ($list -join "`n"))
foreach ($f in Get-ChildItem "$root\third_party\pdfium" -Recurse -File | Where-Object { $_.Extension -ne '.dll' }) { [void]$w.AppendLine("`n" + '=' * 78 + "`nPDFium: $($f.Name)`n`n" + (Get-Content -LiteralPath $f.FullName -Raw)) }
foreach ($k in $texts.Keys) { [void]$w.AppendLine("`n" + '=' * 78 + "`n" + ($texts[$k] -join ', ') + "`n`n" + $k) }
Set-Content "$out\LICENZE.txt" $w.ToString() -Encoding utf8BOM

$rel = 'C:\turbopdf-target\main\release'
Copy-Item "$rel\turboPDF.exe", "$rel\turbopdf-worker.exe", "$rel\turbopdf-cli.exe", "$root\third_party\pdfium\pdfium.dll" $out -Force
Copy-Item "$root\packaging\LEGGIMI.txt", "$root\packaging\Installa.cmd" $out -Force
# niente che riconduca a chi ha compilato
foreach ($f in Get-ChildItem $out -Include *.exe, *.dll, *.txt -Recurse) {
    $text = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($f.FullName))
    if ($text.Contains($HOME, 'OrdinalIgnoreCase') -or $text.Contains($HOME.Replace('\', '/'), 'OrdinalIgnoreCase')) { throw "$($f.Name) contiene il percorso personale $HOME" }
}
$zip = "$root\dist\$name.zip"
Compress-Archive "$out\*" $zip -Force
$sha = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
# a capo Unix: con quello di Windows `sha256sum -c` cerca un file che non esiste
Set-Content "$zip.sha256" "$sha  $name.zip`n" -NoNewline
"{0} pacchetti di terzi, archivio {1:N1} MB" -f $packages.Count, ((Get-Item $zip).Length / 1MB)
"SHA-256 $sha"
