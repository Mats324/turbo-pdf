# Elenca i controlli che il programma espone all'accessibilità: nome, tipo, riquadro sullo schermo. Uso: elementi.ps1 <pid>
param([int]$Id)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$c = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ProcessIdProperty, $Id)
$req = [System.Windows.Automation.CacheRequest]::new()
foreach ($p in 'NameProperty', 'ControlTypeProperty', 'BoundingRectangleProperty', 'IsEnabledProperty', 'IsOffscreenProperty') { $req.Add([System.Windows.Automation.AutomationElement]::$p) }
$req.Add([System.Windows.Automation.TogglePattern]::ToggleStateProperty); $req.Add([System.Windows.Automation.SelectionItemPattern]::IsSelectedProperty)
$on = $req.Activate()
$out = foreach ($w in [System.Windows.Automation.AutomationElement]::RootElement.FindAll('Children', $c)) {
    foreach ($e in $w.FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition)) {
        $r = $e.Cached.BoundingRectangle
        if ($r.IsEmpty) { continue }
        [pscustomobject]@{ nome = $e.Cached.Name; tipo = $e.Cached.ControlType.ProgrammaticName -replace 'ControlType\.'; x = $r.X; y = $r.Y; w = $r.Width; h = $r.Height; attivo = $e.Cached.IsEnabled; acceso = ("$($e.GetCachedPropertyValue([System.Windows.Automation.TogglePattern]::ToggleStateProperty))" -eq 'On') }
    }
}
$on.Dispose()
ConvertTo-Json @($out) -Compress
