# Samples Kinetra Soak, its WebView2 processes, OBS and vMix every -Every seconds into
# <Out>\samples.csv, and counts new warnings and errors in Kinetra's log (lines copied to
# <Out>\log-issues.txt). Runs until -Hours have passed or Ctrl+C. Read-only: it never touches
# Kinetra, its settings or any other app.
#
#   powershell -ExecutionPolicy Bypass -File scripts\soak\record.ps1 -Out C:\soak\S0 -Hours 1
param(
  [Parameter(Mandatory = $true)][string]$Out,
  [double]$Hours = 8,
  [int]$Every = 30,
  [string]$InstallDir = "$env:LOCALAPPDATA\Kinetra Soak",
  [string]$Log = "$env:LOCALAPPDATA\no.rorvikmedieteknikk.kinetra.soak\logs\kinetra.log"
)
$ErrorActionPreference = 'Stop'
[Threading.Thread]::CurrentThread.CurrentCulture = [Globalization.CultureInfo]::InvariantCulture
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$csv = Join-Path $Out 'samples.csv'
$issues = Join-Path $Out 'log-issues.txt'
$cores = [Environment]::ProcessorCount
$install = [IO.Path]::GetFullPath($InstallDir).TrimEnd('\') + '\'

$cols = 'time,elapsed_s,app_pid,app_mb,app_handles,app_threads,app_cpu,wv_count,wv_mb,wv_handles,wv_threads,wv_cpu,total_mb,total_cpu,obs_mb,obs_cpu,vmix_mb,vmix_cpu,log_warn,log_error,page_failed,ndi_dropping,app_restarts,commit_gb'
if (-not (Test-Path $csv)) { Set-Content -Path $csv -Value $cols -Encoding ascii }

$prevCpu = @{}      # pid -> TotalProcessorTime (ms) at the previous sample
$prevWall = $null
$logOffset = if (Test-Path $Log) { (Get-Item $Log).Length } else { 0 }
$warn = 0; $err = 0; $pageFailed = 0; $ndiDropping = 0; $restarts = 0; $lastPid = $null
$start = Get-Date
$end = $start.AddHours($Hours)

function Group-Stats($procs, $wall) {
  $mb = 0.0; $h = 0; $t = 0; $cpu = 0.0
  foreach ($p in $procs) {
    try {
      $mb += $p.PrivateMemorySize64 / 1MB
      $h += $p.HandleCount
      $t += $p.Threads.Count
      $ms = $p.TotalProcessorTime.TotalMilliseconds
      if ($null -ne $wall -and $prevCpu.ContainsKey($p.Id)) { $cpu += ($ms - $prevCpu[$p.Id]) }
      $script:nextCpu[$p.Id] = $ms
    } catch { }   # the process ended between listing and reading
  }
  $pct = if ($null -ne $wall -and $wall -gt 0) { [math]::Round(100.0 * $cpu / $wall / $cores, 3) } else { $null }
  return @([math]::Round($mb, 1), $h, $t, $pct)
}

while ((Get-Date) -lt $end) {
  $now = Get-Date
  $wall = if ($null -ne $prevWall) { ($now - $prevWall).TotalMilliseconds } else { $null }
  $script:nextCpu = @{}
  $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, Name, ExecutablePath
  $app = $all | Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($install, 'OrdinalIgnoreCase') -and $_.Name -notlike 'msedgewebview2*' } | Select-Object -First 1

  $row = @{}
  if ($app) {
    if ($null -ne $lastPid -and $lastPid -ne $app.ProcessId) { $restarts++ }
    $lastPid = $app.ProcessId
    # Every descendant of the app (WebView2 browser, renderers, GPU, utility processes).
    $kids = @(); $frontier = @($app.ProcessId)
    while ($frontier.Count) {
      $next = @($all | Where-Object { $frontier -contains $_.ParentProcessId } | ForEach-Object { $_.ProcessId })
      $kids += $next; $frontier = $next
    }
    $appP = @(Get-Process -Id $app.ProcessId -ErrorAction SilentlyContinue)
    $kidP = @(if ($kids.Count) { Get-Process -Id $kids -ErrorAction SilentlyContinue })
    $as = Group-Stats $appP $wall
    $ws = Group-Stats $kidP $wall
    $row.app = @($app.ProcessId) + $as
    $row.wv = @($kidP.Count) + $ws
    $row.total_mb = [math]::Round($as[0] + $ws[0], 1)
    $row.total_cpu = if ($null -ne $as[3] -and $null -ne $ws[3]) { [math]::Round($as[3] + $ws[3], 3) } else { $null }
  } else {
    $row.app = @('', '', '', '', ''); $row.wv = @('', '', '', '', ''); $row.total_mb = ''; $row.total_cpu = ''
  }
  $obs = Group-Stats @(Get-Process -Name obs64 -ErrorAction SilentlyContinue) $wall
  $vmix = Group-Stats @(Get-Process -Name vMix64, vMix -ErrorAction SilentlyContinue) $wall

  # New log lines since the last sample (the log is truncated past 5 MB: start over then).
  if (Test-Path $Log) {
    $len = (Get-Item $Log).Length
    if ($len -lt $logOffset) { $logOffset = 0 }
    if ($len -gt $logOffset) {
      $fs = [IO.File]::Open($Log, 'Open', 'Read', 'ReadWrite')
      try {
        $fs.Seek($logOffset, 'Begin') | Out-Null
        $reader = New-Object IO.StreamReader($fs)
        $text = $reader.ReadToEnd()
        $logOffset = $len
      } finally { $fs.Dispose() }
      foreach ($line in ($text -split "`n")) {
        if ($line -match '^\S+\s+(WARN|ERROR)\s') {
          if ($Matches[1] -eq 'WARN') { $warn++ } else { $err++ }
          if ($line -match 'page failed') { $pageFailed++ }
          if ($line -match 'NDI source .*: dropping frames') { $ndiDropping++ }
          Add-Content -Path $issues -Value $line.TrimEnd() -Encoding utf8
        }
      }
    }
  }

  $os = Get-CimInstance Win32_OperatingSystem -Property TotalVirtualMemorySize, FreeVirtualMemory
  $commit = [math]::Round(($os.TotalVirtualMemorySize - $os.FreeVirtualMemory) / 1MB, 2)
  $vals = @($now.ToString('o'), [math]::Round(($now - $start).TotalSeconds)) + $row.app + $row.wv +
    @($row.total_mb, $row.total_cpu, $obs[0], $obs[3], $vmix[0], $vmix[3], $warn, $err, $pageFailed, $ndiDropping, $restarts, $commit)
  Add-Content -Path $csv -Value ($vals -join ',') -Encoding ascii

  $prevCpu = $script:nextCpu
  $prevWall = $now
  $sleep = $Every - ((Get-Date) - $now).TotalSeconds
  if ($sleep -gt 0) { Start-Sleep -Milliseconds ([int]($sleep * 1000)) }
}
