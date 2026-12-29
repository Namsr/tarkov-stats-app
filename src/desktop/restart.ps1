$ErrorActionPreference = 'Stop'
$app = $env:TS_EXE
$setup = $env:TS_SETUP
$folder = [IO.Path]::GetDirectoryName($app)
$parent = Get-Process -Id ([int]$env:TS_PARENT) -ErrorAction SilentlyContinue
if ($parent -and !$parent.WaitForExit(30000)) { exit 1 }
try {
    if ((Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash -ne $env:TS_HASH) { throw 'Checksum mismatch' }
    $options = @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/NOCLOSEAPPLICATIONS','/NORESTARTAPPLICATIONS','/APPUPDATE=1',('/LANG=' + $env:TS_LANGUAGE),('/DIR=' + [char]34 + $folder + [char]34))
    $run = Start-Process -FilePath $setup -ArgumentList $options -WindowStyle Hidden -Wait -PassThru
    if ($run.ExitCode -ne 0) { throw 'Installer error' }
} catch {
    Add-Type -AssemblyName System.Windows.Forms
    $message = if ($env:TS_LANGUAGE -eq 'russian') { 'Не удалось установить обновление. Попробуйте ещё раз позже.' } else { 'Update failed. Please try again later.' }
    [void][System.Windows.Forms.MessageBox]::Show($message, 'Tarkov Stats')
} finally {
    Remove-Item -LiteralPath $setup -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $app -PathType Leaf) { Start-Process -FilePath $app -WorkingDirectory $folder -WindowStyle Normal }
}
