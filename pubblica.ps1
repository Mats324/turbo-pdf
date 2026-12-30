# Unico modo di aggiornare la repository: pubblica il ramo main in un solo commit. Cronologia e altri rami restano su questo PC. Uso: pubblica.ps1 [-Prova]
param([switch]$Prova, [string]$Repo = 'Mats324/turbo-pdf')
$ErrorActionPreference = 'Stop'
Set-Location C:\turbopdf
function Stop-With($m) { Write-Host "FERMO: $m"; exit 1 }
if (git status --porcelain) { Stop-With 'ci sono modifiche non salvate in un commit' }
if ((git branch --show-current) -ne 'main') { Stop-With 'non sei su main' }

# niente che riconduca a una persona o apra una porta
$bad = @(git ls-files | Where-Object { $_ -match '\.(pfx|p12|pem|key|env|zip|exe|log)$' })
$mail = git config user.email
$words = @($env:USERNAME, $HOME, $HOME.Replace('\', '/'), (Split-Path (Get-Item C:\turbopdf).Target))
if ($mail -notlike '*@users.noreply.github.com') { $words += $mail }
foreach ($w in $words | Where-Object { $_.Length -gt 3 }) { $bad += @(git grep -aIil -F -e $w -- . ':!third_party/*/licenses' ':!vendor') }
$bad += @(git grep -aIlE -e 'gh[pousr]_[A-Za-z0-9]{30}|github_pat_[A-Za-z0-9_]{30}|sk-ant-[a-z0-9]+-[A-Za-z0-9_-]{30}|AKIA[0-9A-Z]{16}|BEGIN [A-Z ]*PRIVATE KEY' -- . ':!pubblica.ps1')
if ($bad = $bad | Where-Object { $_ } | Sort-Object -Unique) { Stop-With "da controllare prima di pubblicare:`n$($bad -join "`n")" }
if ($mail -notlike '*@users.noreply.github.com') { Stop-With "l'email dei commit è personale: usa quella anonima di GitHub" }

$tree = git rev-parse 'HEAD^{tree}'
$url = "https://github.com/$Repo.git"
$there = (git ls-remote $url refs/heads/main) -split '\s' | Select-Object -First 1
if ($there) { git fetch -q $url main; if ((git rev-parse 'FETCH_HEAD^{tree}') -eq $tree) { 'Già allineata.'; exit 0 } }
if ($Prova) { "Pronta: $((git ls-files).Count) file"; exit 0 }
$commit = @('turboPDF', '', 'Lettore, editor e convertitore PDF per Windows.', '', 'Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>') -join "`n" | git commit-tree $tree
git push -q --force-with-lease="refs/heads/main:$there" $url "${commit}:refs/heads/main"
if ($LASTEXITCODE) { Stop-With 'invio non riuscito' }
git fetch -q $url main
if ((git rev-parse 'FETCH_HEAD^{tree}') -ne $tree -or (git rev-list --count FETCH_HEAD) -ne 1) { Stop-With 'la copia pubblica non corrisponde' }
"Allineata: $Repo, un commit, contenuto identico."
