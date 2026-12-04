param([Parameter(Mandatory)][string]$Msi)
$ErrorActionPreference = 'Stop'
$Msi = (Resolve-Path $Msi).Path
$binary = Join-Path $env:LOCALAPPDATA 'Programs/dutop/dutop-desktop.exe'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'dutop.lnk'
$desktopShortcut = Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'Dutop.lnk'
$log = Join-Path $PWD 'target/msi-install.log'
$process = Start-Process msiexec.exe -ArgumentList @('/i', "`"$Msi`"", '/qn', '/norestart', '/l*v', "`"$log`"") -Wait -PassThru
if ($process.ExitCode -notin @(0, 3010)) { Get-Content $log -Tail 100; throw "MSI install failed: $($process.ExitCode)" }
try {
    if (!(Test-Path $binary) -or !(Test-Path $shortcut)) { throw 'Executable or Start menu shortcut is missing' }
    if (!(Test-Path $desktopShortcut)) { throw 'Desktop shortcut Dutop is missing' }
    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut($desktopShortcut)
    if ($link.TargetPath -ne $binary) { throw "Desktop shortcut points to the wrong executable: $($link.TargetPath)" }
    foreach ($name in @('LICENSE', 'THIRD-PARTY-NOTICES.txt', 'README.txt')) {
        if (!(Test-Path (Join-Path (Split-Path $binary) $name))) { throw "Missing $name" }
    }
    $versionOutput = Join-Path $PWD 'target/desktop-version.txt'
    $versionCheck = Start-Process $binary -ArgumentList '--version' -RedirectStandardOutput $versionOutput -Wait -PassThru
    $expectedVersion = python -c "import tomllib; print('dutop-desktop ' + tomllib.load(open('Cargo.toml','rb'))['package']['version'])"
    if ($versionCheck.ExitCode -ne 0 -or (Get-Content $versionOutput -Raw).Trim() -ne $expectedVersion) { throw 'Installed executable failed exact-version smoke check' }
    $desktopError = Join-Path $PWD 'target/desktop-stderr.txt'
    $app = Start-Process $binary -RedirectStandardError $desktopError -PassThru
    try {
        $deadline = (Get-Date).AddSeconds(30)
        do {
            Start-Sleep -Milliseconds 250
            $app.Refresh()
            if ($app.HasExited) { throw "Desktop exited before showing a window: $($app.ExitCode)" }
        } while (($app.MainWindowHandle -eq 0 -or $app.MainWindowTitle -ne 'dutop') -and (Get-Date) -lt $deadline)
        if ($app.MainWindowHandle -eq 0 -or $app.MainWindowTitle -ne 'dutop') {
            Get-Content $desktopError
            throw "Desktop did not show its main window; observed title: '$($app.MainWindowTitle)'"
        }
        if (!$app.CloseMainWindow()) { throw 'Could not request normal desktop shutdown' }
        if (!$app.WaitForExit(10000)) { throw 'Desktop did not stop after closing its window' }
        if ($app.ExitCode -ne 0) { throw 'Desktop shutdown failed' }
    } finally {
        if (!$app.HasExited) { $app.Kill() }
        $app.Dispose()
    }
} finally {
    $remove = Start-Process msiexec.exe -ArgumentList @('/x', "`"$Msi`"", '/qn', '/norestart') -Wait -PassThru
    if ($remove.ExitCode -notin @(0, 3010)) { throw "MSI uninstall failed: $($remove.ExitCode)" }
    if ((Test-Path $binary) -or (Test-Path $shortcut) -or (Test-Path $desktopShortcut)) { throw 'Uninstall left executable or shortcut behind' }
}
