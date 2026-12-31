# Embedded by the Rust updater (no execution-policy changes). Keep this file
# compatible with Windows PowerShell 5.1; the helper needs no Utility cmdlets.
# Native handles for each ordinary target directory deny rename/delete until
# after restart. Only the target folder allows Inno its ordinary write access.
# Recheck object type rather than following an unsupported directory alias.
function Test-TarkovDestination([string]$folder,$guard) {
    try {
        if (!$guard -or $guard.IsInvalid -or $guard.IsClosed) { return $false }
        $current = [IO.DirectoryInfo]::new($folder)
        while ($null -ne $current) {
            $attrs = [IO.File]::GetAttributes($current.FullName)
            if (!($attrs -band [IO.FileAttributes]::Directory) -or ($attrs -band [IO.FileAttributes]::ReparsePoint)) { return $false }
            $current = $current.Parent
        }
        return $true
    } catch { return $false }
}

function Invoke-TarkovRestart {
    $ErrorActionPreference = 'Stop'
    # A missing handoff signal means no permission to use this path.
    $raw = [Console]::In.ReadLine()
    if (!$raw -or $raw -notmatch '^[1-9][0-9]*(,[1-9][0-9]*)+$') { return 'path' }
    $ids = $raw.Split(',')
    $pin = [Microsoft.Win32.SafeHandles.SafeFileHandle]::new([IntPtr]([Int64]$ids[0]), $true)
    $dirs = [Collections.Generic.List[Microsoft.Win32.SafeHandles.SafeFileHandle]]::new()
    for ($i=1; $i -lt $ids.Length; $i++) {
        $dirs.Add([Microsoft.Win32.SafeHandles.SafeFileHandle]::new([IntPtr]([Int64]$ids[$i]), $true))
    }
    $app = $env:TS_EXE
    $setup = $env:TS_SETUP
    $folder = [IO.Path]::GetDirectoryName($app)
    $parent = $null
    $stream = $null
    $sha = $null
    $run = $null
    $reopen = $false
    $errorCode = $null
    $finished = $true
    $stage = 'wait'
    try {
        try {
            $parent = [Diagnostics.Process]::GetProcessById([int]$env:TS_PARENT)
        } catch [ArgumentException] {
            # The journal already exited before this helper started.
        }
        if ($parent -and !$parent.WaitForExit(30000)) { throw 'wait' }
        $stage = 'path'
        if (!(Test-TarkovDestination $folder $dirs[$dirs.Count - 1])) { throw 'path' }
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
        if (!$run.WaitForExit(120000)) {
            # Never kill an installer that may be writing files, and never
            # start the journal over an unfinished installation.
            $finished = $false
            $reopen = $false
            $stage = 'install-pending'
            throw 'install-pending'
        }
        if ($run.ExitCode -ne 0) { $stage = 'install-' + $run.ExitCode; throw 'install' }
    } catch {
        # Report only a fixed stage or numeric installer exit code, never paths or credentials.
        $errorCode = $stage
    } finally {
        if ($run) { $run.Dispose() }
        if ($sha) { $sha.Dispose() }
        if ($stream) { $stream.Dispose() }
        if ($parent) { $parent.Dispose() }
        $pin.Dispose()
        # The entire parent path is still pinned here. This is the single
        # reserved filename from this download, never a scan or a recursive delete.
        if ($finished) { try { [IO.File]::Delete($setup) } catch { } }
    }
    if ($reopen) {
        $image = $null
        try {
            if (!(Test-TarkovDestination $folder $dirs[$dirs.Count - 1])) { throw 'restart' }
            $attrs = [IO.File]::GetAttributes($app)
            if (($attrs -band [IO.FileAttributes]::ReparsePoint) -or ($attrs -band [IO.FileAttributes]::Directory)) { throw 'restart' }
            $image = [IO.File]::Open($app, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
            $start = [Diagnostics.ProcessStartInfo]::new()
            $start.FileName = $app
            $start.WorkingDirectory = $folder
            $start.UseShellExecute = $false
            $start.WindowStyle = [Diagnostics.ProcessWindowStyle]::Normal
            $opened = [Diagnostics.Process]::Start($start)
            $opened.Dispose()
        } catch {
            if ($errorCode) { $errorCode += '/restart' } else { $errorCode = 'restart' }
        } finally { if ($image) { $image.Dispose() } }
    }
    foreach ($dir in $dirs) { $dir.Dispose() } # Do not keep pins while a user reads an alert.
    return $errorCode
}

function Show-TarkovUpdateResult {
    $code = Invoke-TarkovRestart
    if ($code) {
        [void][Reflection.Assembly]::Load('System.Windows.Forms, Version=4.0.0.0, Culture=neutral, PublicKeyToken=b77a5c561934e089')
        $message = if ($env:TS_LANGUAGE -eq 'russian') { 'Не удалось завершить обновление. Код: ' } else { 'The update could not be completed. Code: ' }
        if ($code -eq 'install-pending') {
            $message = if ($env:TS_LANGUAGE -eq 'russian') { 'Установщик ещё работает. Дождитесь его завершения и затем откройте TarkovStats.' } else { 'The installer is still running. Wait for it to finish, then open TarkovStats.' }
        } else {
            $message += $code
            if ($code -eq 'restart' -or $code -eq 'path' -or $code.EndsWith('/restart')) {
                $nextStep = if ($env:TS_LANGUAGE -eq 'russian') { 'Запустите установщик Tarkov Stats со страницы Releases на GitHub. Не удаляйте журнал.' } else { 'Run the Tarkov Stats installer from GitHub Releases. Do not delete your journal.' }
                $message += [Environment]::NewLine + $nextStep
            }
        }
        [void][System.Windows.Forms.MessageBox]::Show($message, 'Tarkov Stats')
        exit 1
    }
}
