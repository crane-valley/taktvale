$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
if ([Environment]::UserName -ne 'ContainerUser') { throw 'Expected ContainerUser' }
$dir = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $dir | Out-Null
$zip = Join-Path $dir 'sample.zip'
$file = [IO.File]::Open($zip, [IO.FileMode]::CreateNew)
try { [Console]::OpenStandardInput().CopyTo($file) } finally { $file.Dispose() }
$install = Join-Path $dir 'new install'
Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::ExtractToDirectory($zip, $install)
foreach ($arguments in 'run --sample', 'inspect 3 --sample') {
    $start = New-Object System.Diagnostics.ProcessStartInfo
    $start.FileName = Join-Path $install 'taktvale\taktvale.exe'
    $start.Arguments = $arguments
    $start.WorkingDirectory = $dir
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $proc = [Diagnostics.Process]::Start($start)
    $proc.StandardOutput.BaseStream.CopyTo([Console]::OpenStandardOutput())
    $proc.WaitForExit()
    if ($proc.ExitCode -ne 0) { throw 'Packaged sample failed' }
}
