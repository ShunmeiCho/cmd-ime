# The program itself on the cloud desktop: its keys go in from outside through its own keyboard hook, nothing else of this
# script switches while it is tried, and what was typed says what came of it. Loaded by modes.ps1, like gaps.ps1, whose
# functions it uses. Nothing here is the acceptance: that is on a real machine.
#
# Beside lab.exe there have to be winime.exe and winimectl.exe in the folder product, and in product/stall the two built
# with the feature that takes the hook away.

Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

namespace Lab {
  public static class Product {
    [DllImport("user32.dll")] static extern void keybd_event(byte key, byte scan, uint what, IntPtr extra);
    [DllImport("user32.dll")] static extern void mouse_event(uint what, int x, int y, int data, IntPtr extra);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Area area);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string kind, string title);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr window, uint message, IntPtr what, IntPtr value);
    [StructLayout(LayoutKind.Sequential)] struct Area { public int Left, Top, Right, Bottom; }

    public static double[] Sent;
    // Sends every key at its time. Below zero it is the mouse: a button down, a button up, one step of the wheel.
    public static void Play(double[] times, int[] keys, int[] scans, uint[] how) {
      var clock = Stopwatch.StartNew();
      Sent = new double[times.Length];
      for (int n = 0; n < times.Length; n++) {
        for (double left; (left = times[n] - clock.Elapsed.TotalMilliseconds) > 0;) { if (left > 20) Thread.Sleep(1); else Thread.SpinWait(50); }
        Sent[n] = Math.Round(clock.Elapsed.TotalMilliseconds, 1);
        if (keys[n] >= 0) keybd_event((byte)keys[n], (byte)scans[n], how[n], IntPtr.Zero);
        else if (keys[n] == -3) mouse_event(0x800, 0, 0, 120, IntPtr.Zero);
        else mouse_event(keys[n] == -1 ? 2u : 4u, 0, 0, 0, IntPtr.Zero);
      }
    }
    // Far to the right, where a click puts the cursor behind the text.
    public static void PointInto(IntPtr window) {
      Area area;
      if (!GetWindowRect(window, out area)) throw new Exception("the window has no place");
      SetCursorPos(area.Right - 60, area.Top + (area.Bottom - area.Top) * 3 / 4);
    }
    public static IntPtr Main() { return FindWindowW("WinIME", null); }
    public static bool IndicatorIsUp() { var window = FindWindowW("WinIME.Indicator", null); return window != IntPtr.Zero && IsWindowVisible(window); }
    public static void Quit() { PostMessageW(Main(), 0x10, IntPtr.Zero, IntPtr.Zero); }
  }
}
'@
Add-Type -AssemblyName System.Drawing

function Save-Picture($file) {
  $picture = [Drawing.Bitmap]::new(1024, 768)
  $canvas = [Drawing.Graphics]::FromImage($picture)
  try { $canvas.CopyFromScreen(0, 0, 0, 0, $picture.Size); $picture.Save($file) } finally { $canvas.Dispose(); $picture.Dispose() }
}

$sides = @{ left = 0xa2, 0x1d, 0, 'us'; right = 0xa3, 0x1d, 1, 'pinyin' }
$types_as = @{ us = 'nihao '; pinyin = '你好' }
$log_file = "$env:LOCALAPPDATA/WinIME/log.txt"
$settings_file = "$env:APPDATA/WinIME/config.json"

function Read-Log { @(Get-Content $log_file -Encoding utf8 -ErrorAction Ignore) }
function Count-Log($text) { @(Read-Log | Where-Object { $_ -like "*$text*" }).Count }

# What a command prints and its exit code. It has no window, so the one in front stays there.
function Ask-Program {
  $start = [Diagnostics.ProcessStartInfo]::new("$script:folder/winimectl.exe")
  $args | ForEach-Object { $start.ArgumentList.Add($_) }
  $start.RedirectStandardOutput = $start.RedirectStandardError = $start.CreateNoWindow = $true
  $start.StandardOutputEncoding = $start.StandardErrorEncoding = [Text.UTF8Encoding]::new($false)
  $run = [Diagnostics.Process]::Start($start)
  $said = $run.StandardOutput.ReadToEnd() + $run.StandardError.ReadToEnd()
  $run.WaitForExit()
  Record @{ cell = $script:cell; step = 'command'; words = "$args"; exit = $run.ExitCode; said = $said }
  [pscustomobject]@{ code = $run.ExitCode; text = $said.TrimEnd() }
}

# Started like every program that is typed into, not elevated.
function Start-Product($folder) {
  $script:folder = "$PWD/$folder".Replace('/', '\')
  $starter = Start-Caller $script:program
  try { $number = Tell $starter "start`t$script:folder\winime.exe`t" } finally { $starter.StandardInput.WriteLine('quit') }
  if ($number -notlike '0x*') { throw "it did not start: $number" }
  for ($n = 0; $n -lt 40; $n++) {
    if ([Lab.Product]::Main() -ne [IntPtr]::Zero -and (Ask-Program status).text -like '*hook: installed*') { return [int] $number }
    Pause-For 250
  }
  throw 'it does not say that its hook is installed'
}
function Stop-Product {
  $process = Get-Process winime -ErrorAction Ignore
  if (-not $process) { return 'it was not running' }
  $null = $process.Handle
  [Lab.Product]::Quit()
  $ended = $process.WaitForExit(5000)
  if (-not $ended) { $process.Kill(); throw 'it did not end when it was asked to' }
  "ended with exit code $($process.ExitCode)"
}

# The document has this source, and typing has shown it.
function Begin-With($app, $source) {
  Need-Front $app 'to begin with'
  if ($script:proved -eq $source) { return }
  $null = Send-To $app $(if ($source -eq 'us') { 'pinyin' } else { 'us' })
  $null = Send-To $app $source
  $typed = Type-Into $app
  if ($typed -ne $(if ($source -eq 'us') { 'English' } else { 'Chinese' })) { throw "it typed $typed to begin with" }
  $script:proved = $source
}

# A way: what is done with which Ctrl key, and how long after it the first letter comes.
function Get-Script($what, $side, $gap) {
  $key, $scan, $extended, $null = $sides[$side]
  $down, $up = @($key, $scan, $extended), @($key, $scan, ($extended -bor 2))
  $steps = switch ($what) {
    'tap' { (0, $down), (60, $up) }
    'Ctrl and C' { (0, $down), (60, (0x43, 0x2e, 0)), (100, (0x43, 0x2e, 2)), (160, $up) }
    'click' { (0, $down), (80, (-1, 0, 0)), (120, (-2, 0, 0)), (180, $up) }
    'wheel' { (0, $down), (80, (-3, 0, 0)), (160, $up) }
    'fast click' { (0, $down), (2, (-1, 0, 0)), (30, (-2, 0, 0)), (60, $up) }
    # Windows repeats a key that is held; sent keys have to be repeated here.
    'held' { , (0, $down); for ($at = 500; $at -lt 3000; $at += 33) { , ($at, $down) }; , (3000, $up) }
  }
  $at = $steps[-1][0] + $gap
  foreach ($letter in $probe) {
    $steps += ($at, ($letter[0], $letter[1], 0)), (($at + 30), ($letter[0], $letter[1], 2))
    $at += 80
  }
  # The release of one letter may come after the press of the next one.
  $steps | Sort-Object { $_[0] } -Stable
}

function Try-Keys($app, $way) {
  $what, $side, $gap = $way -split ', '
  $to = $sides[$side][3]
  $from = if ($to -eq 'us') { 'pinyin' } else { 'us' }
  Begin-With $app $from
  $before = Read-App $app
  if ($null -eq $before) { throw 'its text cannot be read' }
  $expected = if ($what -eq 'tap') { $to } else { $from }
  if ($what -like '*click') { [Lab.Product]::PointInto($app.top) }
  $steps = Get-Script $what $side ([int] $gap)
  Need-Front $app 'the keys'
  [Lab.Product]::Play([double[]] ($steps | ForEach-Object { $_[0] }), [int[]] ($steps | ForEach-Object { $_[1][0] }),
    [int[]] ($steps | ForEach-Object { $_[1][1] }), [uint32[]] ($steps | ForEach-Object { $_[1][2] }))
  $sent = [Lab.Product]::Sent
  $typed = Type-Keys $app @() $before { $args[0] -ceq $types_as[$expected] }
  Need-Front $app 'after the keys'
  $right = $typed -ceq $types_as[$expected]
  $script:proved = if ($right) { $expected }
  $layout = '0x{0:x8}' -f [Lab.Native]::LayoutOf($app.top)
  Keep-Row ([ordered]@{
    cell = $script:cell; step = 'result'; program = $app.name; way = $way; typed = $typed; right = $right; layout = $layout; sent = $sent
  })
  "$(if ($right) { 'right' } else { 'WRONG' }): '$typed', $layout"
}

# The command, the indicator and what the program says is there, beside what is typed.
function Try-Command($app, $way) {
  $slot = $way -replace '^switch '
  $to = @{ english = 'us'; chinese = 'pinyin' }[$slot]
  Begin-With $app $(if ($to -eq 'us') { 'pinyin' } else { 'us' })
  Need-Front $app 'the command'
  $said = Ask-Program switch $slot
  $is_up = [Lab.Product]::IndicatorIsUp()
  Pause-For 150
  Save-Picture "$PWD/$Out/$($app.name)-$slot.png"
  $now = (Ask-Program current).text
  $typed = Type-Into $app (Read-App $app) $false $true
  $right = $said.code -eq 0 -and $typed -eq $(if ($to -eq 'us') { 'English' } else { 'Chinese' })
  $script:proved = if ($right) { $to }
  Keep-Row ([ordered]@{ cell = $script:cell; step = 'result'; program = $app.name; way = $way; typed = $typed; right = $right; said = $said.text; now = $now; indicator = $is_up })
  "$(if ($right) { 'right' } else { 'WRONG' }): said '$($said.text)', typed $typed; current: $now; indicator up: $is_up"
}

function Need($condition, $what) { if (-not $condition) { throw $what } }

# A tap in a window of the tool, for everything that is about the program and not about the programs typed into.
function Tap-Once($side) {
  $script:proved = $null
  $said = Try-Keys $script:elsewhere "tap, $side, 80"
  Need ($said -like 'right*') "a tap of $side Ctrl: $said"
}
function Press-Letters($count) {
  for ($n = 0; $n -lt $count; $n++) { Press 0x58 0x2d; Pause-For 40 }
}

$tap_ways = foreach ($gap in 0, 10, 30, 80) { "tap, right, $gap"; "tap, left, $gap" }
$no_tap_ways = foreach ($side in 'right', 'left') { 'Ctrl and C', 'click', 'fast click', 'wheel', 'held' | ForEach-Object { "$_, $side, 80" } }

function Measure-Product {
  $script:caller, $script:program, $script:rows, $script:document, $script:proved = $null, '', @(), $null, $null
  $hosts = 'lab', 'notepad', 'chromium', 'vscode', 'terminal'
  Measure-It 'the program that opens the others' { $script:program = Build-Caller; 'built' }
  Open-Other
  try {
    $null = Bring $script:elsewhere start
    # Without the program the same keys change nothing.
    foreach ($side in 'right', 'left') {
      Measure-It "without the program, $side" {
        for ($n = 1; $n -le 3; $n++) {
          $script:proved = $null
          $said = Try-Keys $script:elsewhere "tap, $side, 80"
          Need ($said -like 'WRONG*') "it switched: $said"
        }
        '3 of 3 stay as they were'
      }
    }
    $script:rows = @()
    Measure-It 'the program starts' {
      $script:number = Start-Product product
      $second = Read-Log | Where-Object { $_ -like '*input source*' -or $_ -like '*off:*' }
      "process $script:number; $($second -join '; ')"
    }
    foreach ($words in 'list', 'current', 'status') { Measure-It "winimectl $words" { $said = Ask-Program $words; "exit $($said.code): $($said.text -replace '\r?\n', ' | ')" } }
    Measure-It 'the settings of a first run' { Need (Test-Path $settings_file) 'there is no file'; (Get-Content $settings_file -Raw | ConvertFrom-Json).bindings.trigger.keyName -join ', ' }
    foreach ($name in $hosts) {
      $script:proved = $null
      Measure-Ways $name $tap_ways $Rounds { if ($script:mode_now -ne 'going') { $script:proved = $null; $script:mode_now = 'going' }; Try-Keys @args }
      Measure-Ways $name @('switch chinese', 'switch english') 1 { if ($script:mode_now -ne 'going') { $script:proved = $null; $script:mode_now = 'going' }; Try-Command @args }
    }
    foreach ($name in 'lab', 'notepad') {
      Measure-Ways $name $no_tap_ways $Rounds { if ($script:mode_now -ne 'going') { $script:proved = $null; $script:mode_now = 'going' }; Try-Keys @args }
    }
    $null = Bring $script:elsewhere 'after the documents'
    Measure-It 'exchanged keys in the settings file' {
      $kept = Get-Content $settings_file -Raw
      $file = $kept | ConvertFrom-Json
      $file.bindings[0].trigger, $file.bindings[1].trigger = $file.bindings[1].trigger, $file.bindings[0].trigger
      $file | ConvertTo-Json -Depth 20 | Set-Content $settings_file -Encoding utf8
      Pause-For 3000
      try {
        $said = foreach ($side in 'right', 'left') {
          $script:proved = $null
          $other = if ($side -eq 'right') { 'left' } else { 'right' }
          # What the key gave before is what the other one has to give now.
          $before_exchange = $sides.Clone()
          $sides[$side], $sides[$other] = ($sides[$side][0..2] + $sides[$other][3]), ($sides[$other][0..2] + $sides[$side][3])
          try { Try-Keys $script:elsewhere "tap, $side, 80" } finally { $before_exchange.Keys | ForEach-Object { $sides[$_] = $before_exchange[$_] } }
        }
        Need (-not ($said -like 'WRONG*')) "$said"
        "$said"
      } finally { Set-Content $settings_file $kept -NoNewline -Encoding utf8; Pause-For 3000 }
    }
    Measure-It 'a window with more rights in front' {
      $again = Count-Log 'saw nothing for a second'
      # This script has them, and whatever it starts.
      $above = Start-Process notepad -PassThru
      try {
        Pause-For 4000
        [Lab.Native]::mouse_event(1, 0, 0, 0, 0)
        $null = [Lab.Native]::SetForegroundWindow($above.MainWindowHandle)
        Pause-For 1000
        $has = [Lab.Native]::ProcessOf([Lab.Native]::GetForegroundWindow()) -eq $above.Id
        Press-Letters 60
        Pause-For 2000
      } finally { $above.Kill() }
      Need $has 'it was not in front'
      $null = Bring $script:elsewhere 'after it'
      Tap-Once right
      "installed again for it: $((Count-Log 'saw nothing for a second') - $again) times; a tap afterwards switches"
    }
    Measure-It 'a thousand keys and the time they took' {
      Tap-Once left
      Press-Letters 520
      (Ask-Program status).text -replace '\r?\n', ' | '
    }
    Measure-It 'nobody touches anything for ten seconds' {
      $process = Get-Process winime
      $began = $process.TotalProcessorTime
      Pause-For 10000
      $process.Refresh()
      "$([Math]::Round(($process.TotalProcessorTime - $began).TotalMilliseconds)) ms of processor time, $([Math]::Round($process.PrivateMemorySize64 / 1MB, 1)) MB, $($process.HandleCount) handles"
    }
    Measure-It 'the watch over the hook was quiet' {
      $said = Count-Log 'saw nothing for a second'
      Need ($said -eq 0) "it said $said times that the hook saw nothing"
      'not a single time'
    }
    Measure-It 'the program ends' { Stop-Product }

    # The other build: its hook is held up, and then taken away.
    Measure-It 'the program with a hook that can fail' { "process $(Start-Product product/stall)" }
    foreach ($loss in @('stall', 1500), @('stall', 12000), @('lose')) {
      Measure-It "the hook is lost: $($loss -join ' ')" {
        $null = Bring $script:elsewhere 'before it'
        # The keys below are for a layout: Pinyin would begin to compose.
        Tap-Once left
        $again = Count-Log 'is installed again'
        $null = Ask-Program @loss
        Press-Letters 20
        for ($n = 0; $n -lt 80 -and (Count-Log 'is installed again') -eq $again; $n++) { Pause-For 250; Press-Letters 1 }
        Need ((Count-Log 'is installed again') -gt $again) 'it was not installed again'
        $noticed = (Read-Log | Where-Object { $_ -like '*installed again*' -or $_ -like '*saw nothing*' } | Select-Object -Last 2) -join '; '
        Tap-Once right
        Tap-Once left
        "after $($n * 290) ms: $noticed; both keys switch"
      }
    }
    Measure-It 'the other build ends' { Stop-Product }
  } finally {
    Get-Process winime -ErrorAction Ignore | Stop-Process -Force
    Copy-Item $log_file "$Out/log.txt" -ErrorAction Ignore
    Measure-It 'a keyboard layout at the end' { $null = Bring $script:elsewhere end; $null = Send-To $script:elsewhere us; 'selected' }
    Close-Other
    if ($script:caller) { $script:caller.StandardInput.WriteLine('quit') }
  }
  $groups = $script:rows | Group-Object program, way -CaseSensitive
  $groups | ForEach-Object { '{0,-60} right {1} of {2}' -f "$($_.Group[0].program), $($_.Group[0].way), in all", @($_.Group | Where-Object right).Count, $_.Count }
  $wrong = @($script:rows | Where-Object { -not $_.right })
  $script:failed += $wrong.Count
  "WRONG in all: $($wrong.Count) of $($script:rows.Count)"
}
