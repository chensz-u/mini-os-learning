param(
    [ValidateSet('doctor','run','test','upgrade-test','debug','build','fs-image','fs-update','host-test','fmt','docs')]
    [string]$Action = 'run',
    [ValidateSet('shell','all','T01','T02','T03','T04','T05','T06','T07','T08','T09','T10','T11','T12','T13','T14','T15','T16','T17','T18','T19','T20','T21','T22','T23','T24','T25','T26','T27','T28','T29','T30','T31','T32','T33','T34','P01')]
    [string]$Case = 'shell',
    [string]$Distro = '',
    [string]$LinuxUser = '',
    [switch]$LowImpact
)
$ErrorActionPreference = 'Stop'
$ProjectRoot = Split-Path -Parent $PSScriptRoot
if (-not $Distro) {
    $Distros = @(& wsl.exe --list --quiet | ForEach-Object { ($_ -replace "`0", '').Trim() } | Where-Object { $_ -match '^Ubuntu' })
    if ($Distros.Count -ne 1) { throw 'Specify -Distro with the name shown by wsl --list --verbose.' }
    $Distro = $Distros[0]
}
$UserArgs = @()
if ($LinuxUser) { $UserArgs = @('-u', $LinuxUser) }
$LinuxHome = (& wsl.exe -d $Distro @UserArgs -- printenv HOME).Trim()
if ($LASTEXITCODE -ne 0 -or -not $LinuxHome.StartsWith('/')) { throw 'Could not locate the Linux home directory.' }
$CommandArgs = @('env', "PATH=$LinuxHome/.cargo/bin:/usr/bin:/bin")
if ($LowImpact) { $CommandArgs += @('CARGO_BUILD_JOBS=1', 'nice', '-n', '19') }
$CommandArgs += @('make', $Action, "CASE=$Case")
& wsl.exe -d $Distro @UserArgs --cd $ProjectRoot -- @CommandArgs
exit $LASTEXITCODE
