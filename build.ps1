# Compila turboPDF dal percorso senza parentesi. Uso: build.ps1 [-Check] [-Test] [-App] [-Release | -Fast]. Prima -Check: gli errori si vedono in secondi, non dopo minuti
param([switch]$Test, [switch]$Check, [switch]$App, [switch]$Release, [switch]$Fast, [string]$Only)
$env:PATH = "$HOME\.cargo\bin;$env:PATH"
Set-Location C:\turbopdf
$env:CARGO_TARGET_DIR = 'C:/turbopdf-target/main'
# i percorsi di chi compila finirebbero negli eseguibili, con il nome utente
$env:CARGO_ENCODED_RUSTFLAGS = @('-C', 'target-feature=+crt-static', "--remap-path-prefix=$HOME=~") -join [char]0x1f
if ($Test) { $env:TURBOPDF_PDFIUM = 'C:\turbopdf\third_party\pdfium\pdfium.dll' }
$a = @($(if ($Check) { "check" } elseif ($Test) { "test" } else { "build" }), '--manifest-path', 'C:\turbopdf\Cargo.toml')
if ($App) { $a += '--workspace' }
if ($Test) { $a += '--no-fail-fast' }
foreach ($o in ($Only -split "," | Where-Object { $_ })) { $a += @('-p', "turbopdf-$o") }
if ($Release) { $a += '--release' }
# finestra compilata in fretta, per provarla: mai per misurare o distribuire
if ($Fast) { $a += @("--release", "--config", "profile.release.package.turbopdf-app.opt-level=0", "--config", "profile.release.package.turbopdf-app.codegen-units=256", "--config", "profile.release.package.turbopdf-app.debug=false") }
$out = cargo @a 2>&1 | ForEach-Object { "$_" }
$code = $LASTEXITCODE
$out | Set-Content C:\turbopdf-target\main.log
$out | Select-String '^error' -Context 0, 5 | Select-Object -First $(if ($env:N) { $env:N } else { 12 }) | ForEach-Object { $_.ToString() }
if ($Test) { $out | Select-String 'test result|FAILED|panicked|^failures' | ForEach-Object { $_.ToString() } }
if (!$Test -and !$Check -and !$code) { Copy-Item C:\turbopdf\third_party\pdfium\pdfium.dll "C:\turbopdf-target\main\$(if ($Release -or $Fast) {"release"} else {"debug"})\" -Force }
"exit $code"
exit $code
