# Embedded by the Rust updater (no execution-policy changes). Keep this file
# compatible with Windows PowerShell 5.1; the helper needs no Utility cmdlets.
function Invoke-TarkovRestart {
    $ErrorActionPreference = 'Stop'
    $app = $env:TS_EXE
    $setup = $env:TS_SETUP
    $folder = [IO.Path]::GetDirectoryName($app)
    $parent = $null
    $stream = $null
    $sha = $null
    $run = $null
    $reopen = $false
    $errorCode = $null
    $stage = 'wait'
    try {
        try {
            $parent = [Diagnostics.Process]::GetProcessById([int]$env:TS_PARENT)
        } catch [ArgumentException] {
            # The journal already exited before this helper started.
        }
        if ($parent -and !$parent.WaitForExit(30000)) { throw 'wait' }
        $reopen = $true
        $stage = 'verify'
        # Keep writers and replacement excluded between verification and launch.
        $stream = [IO.File]::Open($setup, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
        $sha = [Security.Cryptography.SHA256]::Create()
        $actual = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '')
        if (![string]::Equals($actual, $env:TS_HASH, [StringComparison]::OrdinalIgnoreCase)) { throw 'verify' }
        $stage = 'launch'
        $start = [Diagnostics.ProcessStartInfo]::new()
        $start.FileName = $setup
        $start.WorkingDirectory = $folder
        $start.Arguments = '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /NOCLOSEAPPLICATIONS /NORESTARTAPPLICATIONS /APPUPDATE=1 /LANG=' + $env:TS_LANGUAGE + ' /DIR=' + [char]34 + $folder + [char]34
        $start.UseShellExecute = $false
        $start.CreateNoWindow = $true
        $start.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
        $run = [Diagnostics.Process]::Start($start)
        $stage = 'install'
        $run.WaitForExit()
        if ($run.ExitCode -ne 0) { $stage = 'install-' + $run.ExitCode; throw 'install' }
    } catch {
        # Report only a fixed stage or numeric installer exit code, never paths or credentials.
        $errorCode = $stage
    } finally {
        if ($run) { $run.Dispose() }
        if ($sha) { $sha.Dispose() }
        if ($stream) { $stream.Dispose() }
        if ($parent) { $parent.Dispose() }
        try { [IO.File]::Delete($setup) } catch { }
    }
    if ($reopen) {
        try {
            $start = [Diagnostics.ProcessStartInfo]::new()
            $start.FileName = $app
            $start.WorkingDirectory = $folder
            $start.UseShellExecute = $false
            $start.WindowStyle = [Diagnostics.ProcessWindowStyle]::Normal
            $opened = [Diagnostics.Process]::Start($start)
            $opened.Dispose()
        } catch {
            if ($errorCode) { $errorCode += '/restart' } else { $errorCode = 'restart' }
        }
    }
    return $errorCode
}

function Show-TarkovUpdateResult {
    $code = Invoke-TarkovRestart
    if ($code) {
        [void][Reflection.Assembly]::Load('System.Windows.Forms, Version=4.0.0.0, Culture=neutral, PublicKeyToken=b77a5c561934e089')
        $message = if ($env:TS_LANGUAGE -eq 'russian') { 'Не удалось завершить обновление. Код: ' } else { 'The update could not be completed. Code: ' }
        [void][System.Windows.Forms.MessageBox]::Show(($message + $code), 'Tarkov Stats')
        exit 1
    }
}
