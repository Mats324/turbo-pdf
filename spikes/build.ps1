# Compila le prove dal percorso senza parentesi (vedi docs/LEZIONI.md). Uso: build.ps1 [ui|engine ...]
param([string[]]$Name = @('engine', 'ui'))
$env:PATH = "$HOME\.cargo\bin;$env:PATH"
foreach ($n in $Name) {
    $env:CARGO_TARGET_DIR = "C:/turbopdf-target/$n"
    Set-Location "C:\turbopdf\spikes\$n"
    $out = cargo build --release --manifest-path "C:\turbopdf\spikes\$n\Cargo.toml" 2>&1 | ForEach-Object { "$_" }
    $code = $LASTEXITCODE
    $out | Select-String '^error' -Context 0, 9 | Select-Object -First 6 | ForEach-Object { $_.ToString() }
    "$n exit $code"
    if ($code) { exit $code }
}
