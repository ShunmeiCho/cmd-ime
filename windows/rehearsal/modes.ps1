# Looks from outside at the internal mode of input methods, Chinese or English, and at what every way to switch does
# to it. Part own uses two windows of the tool, part hosts the test documents that a self test opens in every
# program, and part restore runs lab restore after a run that ended, one that was stopped and one that was killed.
#
# Only for the cloud desktop. It types and switches without looking for a person, and the tool must not do what it
# tries out here. Nothing of it is a measurement for the protocol.
#
# Every reading goes to OUT/PART.jsonl as it came. The exit code is the number of things that could not be measured or,
# in part restore, that came out wrong. What a switch does to a mode is a finding and no reason to fail.
param(
  [Parameter(Mandatory)] [ValidateSet('own', 'hosts', 'restore')] [string] $Part,
  [Parameter(Mandatory)] [string] $Out,
  [string] $Lab = "$PWD/lab.exe",
  [string] $Protocol = 'windows/lab/PROTOCOL.md',
  [int] $Times = 3,
  [int] $Writes = 1
)
$ErrorActionPreference = 'Stop'
$null = New-Item -ItemType Directory -Force $Out
$journal = "$Out/$Part.jsonl"
$script:failed = 0

#region windows
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;

namespace Lab {
  [StructLayout(LayoutKind.Sequential)]
  public struct GuiThread {
    public int Size;
    public int Flags;
    public IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret;
    public int Left, Top, Right, Bottom;
  }

  public static class Native {
    [DllImport("user32.dll")] public static extern void mouse_event(uint what, int x, int y, uint data, IntPtr extra);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint what, IntPtr extra);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string kind, string title);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr window, StringBuilder text, int room);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr what, IntPtr value);
    [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr what, IntPtr value, uint how, uint limit, out IntPtr answer);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread, ref GuiThread info);
    [DllImport("user32.dll")] static extern IntPtr GetKeyboardLayout(uint thread);
    [DllImport("imm32.dll")] static extern IntPtr ImmGetDefaultIMEWnd(IntPtr window);

    public static uint ProcessOf(IntPtr window) { uint process; GetWindowThreadProcessId(window, out process); return process; }
    public static string TitleOf(IntPtr window) { var text = new StringBuilder(300); GetWindowTextW(window, text, 300); return text.ToString(); }
    public static bool BannerIsUp() {
      return FindWindowW("STATIC", "  CmdIME lab is typing. Press any key or move the mouse to stop it.") != IntPtr.Zero;
    }

    // The control that has the focus. It may belong to another thread than the window around it.
    static IntPtr FocusIn(IntPtr window) {
      uint process;
      var info = new GuiThread { Size = Marshal.SizeOf(typeof(GuiThread)) };
      bool known = GetGUIThreadInfo(GetWindowThreadProcessId(window, out process), ref info);
      return known && info.Focus != IntPtr.Zero ? info.Focus : window;
    }
    public static long LayoutOf(IntPtr window) {
      uint process;
      return GetKeyboardLayout(GetWindowThreadProcessId(FocusIn(window), out process)).ToInt64() & 0xffffffff;
    }
    public static long InputWindowOf(IntPtr window) { return ImmGetDefaultIMEWnd(FocusIn(window)).ToInt64(); }

    // WM_IME_CONTROL. Null when there was no answer in time.
    public static long? Control(long inputWindow, int command, long value) {
      IntPtr answer;
      if (inputWindow == 0) return null;
      var came = SendMessageTimeoutW(new IntPtr(inputWindow), 0x283, new IntPtr(command), new IntPtr(value), 2, 500, out answer);
      return came == IntPtr.Zero ? (long?)null : answer.ToInt64();
    }
  }
}
'@

function Open($title) {
  # With an empty field. In one that begins with a text the cursor is in front of it.
  $start = [Diagnostics.ProcessStartInfo]::new($Lab, "window $title `"`"")
  $start.RedirectStandardInput = $start.RedirectStandardOutput = $start.CreateNoWindow = $true
  $start.StandardInputEncoding = $start.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
  [Diagnostics.Process]::Start($start)
}
function Ask($window, $what) {
  $window.StandardInput.WriteLine("{`"ask`":`"$what`"}")
  $window.StandardOutput.ReadLine() | ConvertFrom-Json
}
function Pause-For($milliseconds) { Start-Sleep -Milliseconds $milliseconds }

# A program of its own that calls ActivateProfile. Like the tool it is not elevated and handles messages; neither made a
# difference when both were tried, elevated or not and with messages or without. For csc.exe of Windows, so in C# 5.
$caller_source = @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Threading;

static class Caller {
  [ComImport, Guid("71c6e74c-0f28-11d8-a82a-00065b84435c"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
  interface ITfInputProcessorProfileMgr {
    [PreserveSig]
    int ActivateProfile(uint type, ushort language, ref Guid service, ref Guid profile, IntPtr layout, uint flags);
  }

  [StructLayout(LayoutKind.Sequential)]
  struct Message { public IntPtr Window; public uint What; public IntPtr A, B; public uint Time; public int X, Y; }

  [DllImport("user32.dll")] static extern bool PeekMessageW(out Message message, IntPtr window, uint from, uint to, uint how);
  [DllImport("user32.dll")] static extern bool TranslateMessage(ref Message message);
  [DllImport("user32.dll")] static extern IntPtr DispatchMessageW(ref Message message);
  [DllImport("user32.dll")] static extern IntPtr GetKeyboardLayout(uint thread);
  [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
  [DllImport("advapi32.dll")] static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
  [DllImport("advapi32.dll")] static extern bool GetTokenInformation(IntPtr token, int what, IntPtr into, int room, out int length);
  [DllImport("advapi32.dll")] static extern IntPtr GetSidSubAuthorityCount(IntPtr sid);
  [DllImport("advapi32.dll")] static extern IntPtr GetSidSubAuthority(IntPtr sid, uint which);

  static readonly Queue<string> lines = new Queue<string>();

  static void Hear() {
    for (;;) {
      string line = Console.ReadLine();
      lock (lines) lines.Enqueue(line ?? "quit");
      if (line == null) return;
    }
  }

  // The integrity level: 0x2000 is medium, 0x3000 is high.
  static int Level() {
    IntPtr token;
    int length;
    var room = Marshal.AllocHGlobal(256);
    if (!OpenProcessToken(GetCurrentProcess(), 8, out token) || !GetTokenInformation(token, 25, room, 256, out length)) return 0;
    var sid = Marshal.ReadIntPtr(room);
    return Marshal.ReadInt32(GetSidSubAuthority(sid, (uint)Marshal.ReadByte(GetSidSubAuthorityCount(sid)) - 1));
  }

  // The call of the tool, for the whole session.
  static int Activate(ITfInputProcessorProfileMgr manager, ushort language, string service, string profile, long layout, uint flags) {
    Guid first = new Guid(service), second = new Guid(profile);
    return manager.ActivateProfile(layout == 0 ? 1u : 2u, language, ref first, ref second, new IntPtr(layout), flags);
  }

  static void Say(long number) { Console.WriteLine("0x{0:x8}", number & 0xffffffff); }

  [STAThread]
  static void Main() {
    const string none = "00000000-0000-0000-0000-000000000000";
    var manager = (ITfInputProcessorProfileMgr)Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("33c53a50-f456-4884-b049-85fd643ecfed")));
    new Thread(Hear) { IsBackground = true }.Start();
    for (;;) {
      Message message;
      while (PeekMessageW(out message, IntPtr.Zero, 0, 0, 1)) { TranslateMessage(ref message); DispatchMessageW(ref message); }
      string line = null;
      lock (lines) if (lines.Count > 0) line = lines.Dequeue();
      // The flags of the tool. After "plain" without the one for whatever language is active.
      uint flags = 0x20000004;
      if (line != null && line.StartsWith("plain ")) { line = line.Substring(6); flags = 0x20000000; }
      switch (line) {
        case null: Thread.Sleep(5); break;
        case "level": Say(Level()); break;
        case "layout": Say(GetKeyboardLayout(0).ToInt64()); break;
        case "us": Say(Activate(manager, 0x409, none, none, 0x04090409, flags)); break;
        case "ru": Say(Activate(manager, 0x419, none, none, 0x04190419, flags)); break;
        case "pinyin": Say(Activate(manager, 0x804, "81d4e9c9-1d3b-41bc-9e6c-4b40bf79e35e", "fa550b04-5ad7-411f-a5ac-ca038ec515d7", 0, flags)); break;
        case "ja": Say(Activate(manager, 0x411, "03b5835f-f03c-411b-9ce2-aa23e1171e36", "a76c93d9-5523-4e90-aafa-4db112f9ac76", 0, flags)); break;
        default: return;
      }
    }
  }
}
'@

function Build-Caller {
  $folder = [IO.Path]::Combine([IO.Path]::GetTempPath(), 'cmdime-callers')
  $null = New-Item -ItemType Directory -Force $folder
  Set-Content "$folder\caller.cs" $caller_source -Encoding utf8
  $said = & "$env:windir\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /platform:x64 "/out:$folder\caller.exe" "$folder\caller.cs"
  if ($LASTEXITCODE -ne 0) { throw "csc.exe: $said" }
  $said = icacls "$folder\caller.exe" /setintegritylevel Medium
  if ($LASTEXITCODE -ne 0) { throw "icacls: $said" }
  "$folder\caller.exe"
}
function Start-Caller($program) {
  $start = [Diagnostics.ProcessStartInfo]::new($program)
  $start.RedirectStandardInput = $start.RedirectStandardOutput = $start.CreateNoWindow = $true
  [Diagnostics.Process]::Start($start)
}
function Tell($caller, $line) {
  $caller.StandardInput.WriteLine($line)
  $said = $caller.StandardOutput.ReadLine()
  if (-not $said) { throw "the program that calls ActivateProfile ended at $line" }
  $said
}
#endregion

$layouts = @{ us = 0x04090409; pinyin = 0x08040804; ja = 0x04110411; ru = 0x04190419 }
$getConversion, $setConversion, $getOpen, $setOpen = 1, 2, 5, 6

function Record($what) {
  $line = [ordered]@{ time = [DateTime]::UtcNow.ToString('o') }
  foreach ($key in $what.Keys) { $line[$key] = $what[$key] }
  Add-Content $journal ($line | ConvertTo-Json -Compress -Depth 6) -Encoding utf8
}

# Runs one thing to measure. What throws was not measured, and that counts.
# The block sees the variables of this function before those of its caller, so these have names of their own.
function Measure-It($cell_name, $cell_work) {
  $script:cell = $cell_name
  try {
    $cell_found = & $cell_work
    Record @{ cell = $cell_name; found = $cell_found }
    '{0,-52} {1}' -f $cell_name, $cell_found
  } catch {
    $script:failed++
    Record @{ cell = $cell_name; not_measured = "$_"; at = "$($_.InvocationInfo.ScriptLineNumber)" }
    '{0,-52} NOT MEASURED: {1}' -f $cell_name, $_
  }
}

# ---- part own

function Top($window) { [IntPtr] (Ask $window where).top }

# What the window says about itself, on its own thread.
function Inside($window) {
  $answer = Ask $window state
  [ordered]@{
    layout = $answer.state.hkl; service = $answer.state.tsf; mode = $answer.state.mode
    open = $answer.numbers.open; conversion = $answer.numbers.conversion
  }
}

# What another process gets to know about it.
function Outside($top) {
  $input_window = [Lab.Native]::InputWindowOf($top)
  [ordered]@{
    layout = '0x{0:x8}' -f [Lab.Native]::LayoutOf($top); input_window = $input_window -ne 0
    open = [Lab.Native]::Control($input_window, $getOpen, 0)
    conversion = [Lab.Native]::Control($input_window, $getConversion, 0)
  }
}

function Both($window, $step) {
  $top = Top $window
  $seen = [ordered]@{
    cell = $script:cell; step = $step; window = $(if ($window -eq $theirs) { 'theirs' } else { 'other' })
    front = [Lab.Native]::GetForegroundWindow() -eq $top; inside = Inside $window; outside = Outside $top
  }
  Record $seen
  $seen
}

# Brings a window to the front and waits until it has said the same for two seconds.
function Look($window, $step) {
  $top = Top $window
  [Lab.Native]::mouse_event(1, 0, 0, 0, 0)
  $null = [Lab.Native]::SetForegroundWindow($top)
  Settle $window
  if ([Lab.Native]::GetForegroundWindow() -ne $top) { throw "the window did not come to the front ($step)" }
  Both $window $step
}

function Settle($window) {
  $last, $same = '', 0
  for ($n = 0; $n -lt 60 -and $same -lt 8; $n++) {
    Pause-For 250
    $now = Inside $window | ConvertTo-Json -Compress
    $last, $same = $now, $(if ($now -eq $last) { $same + 1 } else { 0 })
  }
  if ($same -lt 8) { throw 'the state of the window does not come to rest' }
}

function Press($key, $scan) { 0, 2 | ForEach-Object { [Lab.Native]::keybd_event($key, $scan, $_, 0) } }

function Is-Chinese($seen) { $seen.inside.layout -eq '0x08040804' -and $seen.inside.mode -like 'open,native*' }
function Is-English($seen) { $seen.inside.layout -eq '0x08040804' -and $seen.inside.mode -notlike 'open,native*' }

# message, profile and both are the paths of the protocol. keys is what a person presses: Win and Space.
function Switch-By($path, $window, $source) {
  $top = Top $window
  if ([Lab.Native]::GetForegroundWindow() -ne $top) { throw 'the window to switch in is not in front' }
  if ($path -in 'profile', 'both') {
    if (-not $script:caller) { throw 'there is no program that calls ActivateProfile' }
    $called = Tell $script:caller $source
    if ($called -ne '0x00000000') { throw "ActivateProfile gave $called" }
  }
  if ($path -in 'message', 'both') { $null = [Lab.Native]::PostMessageW($top, 0x50, 0, $layouts[$source]) }
  $wanted = '0x{0:x8}' -f $layouts[$source]
  for ($n = 0; $n -lt 40 -and (Inside $window).layout -ne $wanted; $n++) {
    if ($path -eq 'keys' -and $n % 8 -eq 0) {
      [Lab.Native]::keybd_event(0x5b, 0x5b, 1, 0)
      Pause-For 50
      Press 0x20 0x39
      Pause-For 50
      [Lab.Native]::keybd_event(0x5b, 0x5b, 3, 0)
    }
    Pause-For 125
  }
  if ((Inside $window).layout -ne $wanted) { throw "$path did not switch to $source" }
  Settle $window
  if ([Lab.Native]::GetForegroundWindow() -ne $top) { throw "the window lost the front while $path switched" }
  Both $window "$path to $source"
}

# Pinyin, newly selected by a message, and in the mode that is asked for.
function Begin-In($window, $english) {
  $null = Look $window begin
  $null = Switch-By message $window us
  $seen = Switch-By message $window pinyin
  if ((Is-English $seen) -ne $english) {
    Press 0xa0 0x2a
    Settle $window
    $seen = Both $window 'after Shift'
  }
  if (-not $(if ($english) { Is-English $seen } else { Is-Chinese $seen })) { throw 'Pinyin did not get into the mode to begin with' }
  $seen
}

function Say-Kept($seen) {
  if (Is-English $seen) { 'still English' } elseif (Is-Chinese $seen) { 'back in Chinese' } else { throw 'Pinyin is not active at the end' }
}

# Types the probe into the window in front. What comes out says which mode it really was in.
function Type-Probe($window) {
  $top = Top $window
  $before = (Ask $window read).text
  foreach ($key in (0x4e, 0x31), (0x49, 0x17), (0x48, 0x23), (0x41, 0x1e), (0x4f, 0x18), (0x20, 0x39)) {
    if ([Lab.Native]::GetForegroundWindow() -ne $top) { throw 'the window lost the front while the probe was typed' }
    Press $key[0] $key[1]
    Pause-For 80
  }
  Pause-For 1500
  $after = (Ask $window read).text
  $left = (Ask $window composing).preedit
  Record @{ cell = $script:cell; step = 'probe'; before = $before; after = $after; preedit = $left }
  if ($left) { throw 'the probe is still being composed' }
  $typed = if ($after.StartsWith($before)) { $after.Substring($before.Length) } else { throw 'the probe did not go to the end of the text' }
  if ($typed -eq '你好') { 'Chinese' } elseif ($typed -eq 'nihao ') { 'English' } else { throw "the probe gave something else: $typed" }
}

# A new program for every time. In one that is there already the source to switch to may be the active one, and then the
# call has nothing to do.
function Renew-Caller {
  if ($script:caller) { $script:caller.StandardInput.WriteLine('quit'); $script:caller = $null }
  if (-not $script:program) { throw 'there is no program that calls ActivateProfile' }
  $script:caller = Start-Caller $script:program
  $is = Tell $script:caller level
  if ($is -ne '0x00002000') { throw "the program that calls ActivateProfile runs at level $is" }
}

# ActivateProfile alone, from one source to another. It is prepared as the tool prepares an attempt: the source to begin
# with is selected by the call and the message, so the program and the window both have it. Whether the call then
# switches the window is a finding, and so is what it returns.
function Try-Call($from, $to, $plain) {
  Renew-Caller
  $null = Look $theirs begin
  # By way of another source, so that this one is newly selected.
  $null = Switch-By message $theirs $(if ($from -eq 'us') { 'ru' } else { 'us' })
  $begun = Switch-By both $theirs $from
  if ($from -eq 'pinyin' -and -not (Is-Chinese $begun)) { throw 'Pinyin did not begin in its Chinese mode' }
  $itself, $behind = (Tell $script:caller layout), (Both $other 'before the call').inside.layout
  $called = Tell $script:caller "$plain$to"
  $wanted = '0x{0:x8}' -f $layouts[$to]
  for ($n = 0; $n -lt 40 -and (Inside $theirs).layout -ne $wanted; $n++) { Pause-For 125 }
  Settle $theirs
  $front, $after = (Both $theirs 'after the call'), (Both $other 'after the call').inside.layout
  $did = if ($front.inside.layout -eq $wanted) { 'switched' } else { "NOT switched, still $($front.inside.layout)" }
  $typed = if ($from -in 'us', 'pinyin' -and $to -in 'us', 'pinyin') { ", types $(Type-Probe $theirs)" }
  "gave $called, in front $did$typed; behind $behind then $after; itself $itself then $(Tell $script:caller layout)"
}

# Asks the input method window to change the mode. The numbers are those that the window itself had in it.
function Write-Mode($window, $numbers, $commands) {
  $input_window = [Lab.Native]::InputWindowOf((Top $window))
  $answers = [ordered]@{}
  if ('open' -in $commands) { $answers.open = [Lab.Native]::Control($input_window, $setOpen, [int] [bool] $numbers.open) }
  if ('conversion' -in $commands) { $answers.conversion = [Lab.Native]::Control($input_window, $setConversion, [long] $numbers.conversion) }
  Record @{ cell = $script:cell; step = 'write'; open = $numbers.open; conversion = $numbers.conversion; commands = $commands; answers = $answers }
  if ($answers.Values -contains $null) { throw 'the input method window did not answer' }
  Settle $window
}

function Measure-Own {
  $script:theirs = Open cmdime-theirs
  $script:other = Open cmdime-other
  try {
    Look $theirs start | Out-Null
    Look $other start | Out-Null
    foreach ($case in 'keyboard layout', 'Pinyin, Chinese', 'Pinyin, English') {
      Measure-It "read, $case" {
        $seen = if ($case -eq 'keyboard layout') { $null = Look $theirs begin; Switch-By message $theirs us } else { Begin-In $theirs ($case -like '*English') }
        $null = Look $other 'in front of it'
        $behind = Both $theirs behind
        $say = foreach ($one in $seen, $behind) {
          if ($null -eq $one.outside.open -or $null -eq $one.outside.conversion) { 'no answer'; continue }
          $same = [bool] $one.outside.open -eq $one.inside.open -and $one.outside.conversion -eq $one.inside.conversion
          "$(if ($same) { 'same' } else { 'DIFFERENT' }) ($($one.outside.open), $($one.outside.conversion)) inside ($([int] $one.inside.open), $($one.inside.conversion))"
        }
        if ($say.Count -ne 2) { throw 'one of the two readings is missing' }
        "in front $($say[0]); behind $($say[1])"
      }
    }

    # The numbers of both modes, taken from the window itself.
    $numbers = @{}
    Measure-It 'the numbers of both modes' {
      $numbers.Chinese = (Begin-In $theirs $false).inside
      $numbers.English = (Begin-In $theirs $true).inside
      "Chinese ($($numbers.Chinese.open), $($numbers.Chinese.conversion)), English ($($numbers.English.open), $($numbers.English.conversion))"
    }
    foreach ($to in 'English', 'Chinese') {
      $from_english = $to -eq 'Chinese'
      foreach ($commands in @('conversion'), @('open'), @('open', 'conversion')) {
        for ($time = 1; $time -le $Writes; $time++) {
          Measure-It "write $to, in front, $($commands -join ' and '), $time" {
            $null = Begin-In $theirs $from_english
            Write-Mode $theirs $numbers[$to] $commands
            $seen = Both $theirs written
            "says $($seen.inside.mode), types $(Type-Probe $theirs)"
          }
          Measure-It "write $to, behind, $($commands -join ' and '), $time" {
            $null = Begin-In $theirs $from_english
            $null = Look $other 'in front of it'
            Write-Mode $theirs $numbers[$to] $commands
            $behind = Both $theirs written
            $seen = Look $theirs 'in front again'
            "says $($behind.inside.mode), in front $($seen.inside.mode), types $(Type-Probe $theirs)"
          }
        }
      }
    }
    # What a program would do that remembers the mode of a window.
    foreach ($place in 'in front', 'behind') {
      for ($time = 1; $time -le $Writes; $time++) {
        Measure-It "switch away and back, then write back, $place, $time" {
          $begun = Begin-In $theirs $true
          $null = Switch-By message $theirs us
          $lost = Say-Kept (Switch-By message $theirs pinyin)
          if ($place -eq 'behind') { $null = Look $other 'in front of it' }
          Write-Mode $theirs $begun.inside open, conversion
          $seen = Both $theirs written
          if ($place -eq 'behind') { $null = Look $theirs 'in front again' }
          "$lost, then says $($seen.inside.mode), types $(Type-Probe $theirs)"
        }
      }
    }

    # What the call alone does, in every direction between a layout and an input method and within each kind.
    $script:caller, $script:program = $null, ''
    Measure-It 'the program that calls ActivateProfile' { $script:program = Build-Caller; 'built' }
    # Without the flag for whatever language is active the call is documented to fail between two languages.
    foreach ($plain in '', 'plain ') {
      foreach ($pair in @('us', 'pinyin'), @('pinyin', 'us'), @('us', 'ja'), @('ja', 'us'), @('us', 'ru'), @('ru', 'us'), @('pinyin', 'ja'), @('ja', 'pinyin')) {
        for ($time = 1; $time -le $Times; $time++) {
          Measure-It "$($plain)call alone, $($pair[0]) to $($pair[1]), $time" { Try-Call $pair[0] $pair[1] $plain }
        }
      }
    }

    Measure-It 'no switch, only another window and back' {
      $null = Begin-In $theirs $true
      $null = Look $other elsewhere
      Say-Kept (Look $theirs back)
    }
    # How to leave Pinyin and how to come back to it. The call alone may not get away from it, so there it only comes back.
    foreach ($way in @('message', 'message'), @('both', 'profile'), @('both', 'both'), @('keys', 'keys')) {
      $leave, $return = $way
      $path = if ($leave -eq $return) { $leave } else { "$leave, then $return" }
      for ($time = 1; $time -le $Times; $time++) {
        Measure-It "$path, away and back in the same window, $time" {
          if ($return -in 'profile', 'both') { Renew-Caller }
          $null = Begin-In $theirs $true
          $null = Switch-By $leave $theirs us
          Say-Kept (Switch-By $return $theirs pinyin)
        }
        Measure-It "$path, away elsewhere, back in this window, $time" {
          if ($return -in 'profile', 'both') { Renew-Caller }
          $null = Begin-In $theirs $true
          $null = Look $other elsewhere
          $null = Switch-By $leave $other us
          $null = Both $theirs 'behind, after the first switch'
          $null = Look $theirs back
          Say-Kept (Switch-By $return $theirs pinyin)
        }
        Measure-It "$path, away and back elsewhere, $time" {
          if ($return -in 'profile', 'both') { Renew-Caller }
          $null = Begin-In $theirs $true
          $null = Look $other elsewhere
          $null = Switch-By $leave $other us
          $null = Both $theirs 'behind, after the first switch'
          $null = Switch-By $return $other pinyin
          $null = Both $theirs 'behind, after the second switch'
          Say-Kept (Look $theirs back)
        }
      }
    }
    # An input method of another language is selected elsewhere and left again. A call that reaches every window takes the
    # one behind along.
    foreach ($path in 'message', 'profile', 'both') {
      for ($time = 1; $time -le $Times; $time++) {
        Measure-It "$path, by way of Japanese elsewhere, $time" {
          if ($path -ne 'message') { Renew-Caller }
          $null = Begin-In $theirs $true
          $null = Look $other elsewhere
          $null = Switch-By $path $other ja
          $along = Both $theirs 'behind, in Japanese elsewhere'
          $null = Switch-By $path $other pinyin
          $null = Both $theirs 'behind, in Pinyin elsewhere'
          "behind meanwhile $($along.inside.layout), then $(Say-Kept (Look $theirs back))"
        }
      }
    }
    $null = Look $other end
    $null = Switch-By message $other us
  } finally {
    $theirs, $other | ForEach-Object { $_.StandardInput.WriteLine('{"ask":"quit"}') }
    if ($script:caller) { $script:caller.StandardInput.WriteLine('quit') }
  }
}

# ---- the tool itself, in parts hosts and restore

$left = "$([IO.Path]::GetTempPath())/cmdime-before-run.json"

function Start-Lab($words, $to) {
  $run = Start-Process $Lab -ArgumentList $words -PassThru -NoNewWindow -RedirectStandardOutput "$Out/$to.txt"
  $null = $run.Handle
  $run
}

# The tool refuses to begin while the state from before a run that broke off is still to be put back. Nobody uses this
# desktop, so it is put back here. That this was needed counts, and is noted for whatever comes after it.
function Put-Back($before) {
  if (-not (Test-Path $left)) { return }
  $run = Start-Lab ('restore', '--protocol', $Protocol) "rescue-before-$($before -replace ' ', '-')"
  $run.WaitForExit()
  $script:failed++
  Record @{ cell = $null; step = 'rescued'; before = $before; exit = $run.ExitCode; left_after = (Test-Path $left) }
  "RESCUED before $($before): lab restore ended with $($run.ExitCode), still to be put back: $(Test-Path $left)"
}

# ---- part hosts

# A self test selects Pinyin in every program, types with it and says itself what came out.
function Measure-Hosts {
  $script:heard = 0
  foreach ($name in 'lab', 'notepad', 'chromium', 'vscode', 'terminal') {
    Put-Back "the self test in $name"
    Measure-It "read in $name" {
      $words = 'selftest', '--machine', 'runner', '--protocol', $Protocol, '--folder', "$Out/hosts-$name", '--host', $name, '--pair', '"latin>zh"'
      $run = Start-Lab $words "hosts-$name"
      $asked, $answered, $pairs = 0, 0, @{}
      while (-not $run.HasExited) {
        $top = [Lab.Native]::GetForegroundWindow()
        # Its title is compared and not kept. Documents of the tool only.
        if ([Lab.Native]::TitleOf($top) -like '*cmdime-[ab]-*') {
          $clock = [Diagnostics.Stopwatch]::StartNew()
          $seen = Outside $top
          Record @{ cell = $script:cell; program = (Get-Process -Id ([Lab.Native]::ProcessOf($top)) -ErrorAction Ignore).Name; outside = $seen; took_ms = $clock.ElapsedMilliseconds }
          if ($seen.layout -eq '0x08040804') {
            $asked++
            if ($null -ne $seen.open -and $null -ne $seen.conversion) { $answered++; $pairs["($($seen.open), $($seen.conversion))"]++ }
          }
        }
        Pause-For 100
      }
      $run.WaitForExit()
      if (-not $asked) { throw "Pinyin was never seen in front; the self test ended with $($run.ExitCode)" }
      $script:heard += [bool] $answered
      $list = ($pairs.GetEnumerator() | Sort-Object Name | ForEach-Object { "$($_.Value) x $($_.Name)" }) -join ', '
      $answers = "asked $asked, answered $answered$(if ($list) { ": $list" })"
      # Without what the self test says about its own typing nobody knows which mode was read.
      if ($run.ExitCode -ne 0) { throw "the self test ended with $($run.ExitCode); $answers" }
      $answers
    }
  }
  # One program that is silent is a finding. All of them silent can as well be a fault of this script.
  Measure-It 'an answer from any program' {
    if (-not $script:heard) { throw 'no program answered' }
    "$script:heard of 5 programs"
  }
}

# ---- part restore

function Start-Run($name, $minutes) {
  Start-Lab ('run', '--machine', 'runner', '--minutes', $minutes, '--cell', 'A-lab', '--protocol', $Protocol, '--selftests', "$Out/selftest", '--attempts', "$Out/$name") "$name-run"
}

# Runs lab restore and notes every change of what is in front, which layout it has, and whether the banner of the
# tool is up. The mouse can be moved during the second in which the tool does not yet watch for a person.
function Restore($name, $move) {
  $had = Test-Path $left
  $run = Start-Lab ('restore', '--protocol', $Protocol) "$name-restore"
  $clock = [Diagnostics.Stopwatch]::StartNew()
  $last, $banner, $moved = '', $null, $false
  while (-not $run.HasExited) {
    $top = [Lab.Native]::GetForegroundWindow()
    if ($null -eq $banner -and [Lab.Native]::BannerIsUp()) { $banner = $clock.ElapsedMilliseconds }
    if ($move -and -not $moved -and $null -ne $banner -and $clock.ElapsedMilliseconds -ge $banner + 300) {
      $null = [Lab.Native]::SetCursorPos(200, 200)
      $moved = $true
      Record @{ cell = $script:cell; step = 'mouse moved'; ms = $clock.ElapsedMilliseconds }
    }
    $now = [ordered]@{ own_window = [Lab.Native]::TitleOf($top) -like 'cmdime-[ab]-*'; layout = '0x{0:x8}' -f [Lab.Native]::LayoutOf($top); banner = $null -ne $banner }
    $text = $now | ConvertTo-Json -Compress
    if ($text -ne $last) { Record @{ cell = $script:cell; step = 'restore'; ms = $clock.ElapsedMilliseconds; seen = $now }; $last = $text }
    Pause-For 20
  }
  $run.WaitForExit()
  Record @{ cell = $script:cell; step = 'restore ended'; ms = $clock.ElapsedMilliseconds; exit = $run.ExitCode; left_before = $had; left_after = (Test-Path $left); said = @(Get-Content "$Out/$name-restore.txt") }
  if ($move -and -not $moved) { throw 'the banner was not seen, so the mouse was not moved' }
  [pscustomobject]@{ had = $had; exit = $run.ExitCode; has = Test-Path $left; ms = $clock.ElapsedMilliseconds; said = (Get-Content "$Out/$name-restore.txt" -Raw) }
}

function Wait-Until($wait_seconds, $wait_for, $wait_until) {
  for ($wait = 0; $wait -lt $wait_seconds * 20; $wait++) { if (& $wait_until) { return }; Pause-For 50 }
  throw "waited in vain for $wait_for"
}

function Measure-Restore {
  Put-Back 'the self test that a run needs'
  Measure-It 'the self test that a run needs' {
    $test = Start-Lab ('selftest', '--machine', 'runner', '--protocol', $Protocol, '--folder', "$Out/selftest", '--host', 'lab', '--pair', '"latin>zh"') selftest
    $test.WaitForExit()
    if ($test.ExitCode -ne 0) { throw "it ended with $($test.ExitCode)" }
    'exit 0'
  }
  Measure-It 'after a run that ended' {
    $run = Start-Run ended 1
    $run.WaitForExit()
    if ($run.ExitCode -ne 0) { throw "the run ended with $($run.ExitCode)" }
    $did = Restore ended $false
    if ($did.had -or $did.exit -ne 0 -or $did.has -or $did.said -notlike '*nothing is left to put back*') { throw "wrong: $($did | ConvertTo-Json -Compress)" }
    "nothing was left, exit 0, $($did.ms) ms"
  }
  Measure-It 'after a run that somebody stopped' {
    $run = Start-Run stopped 5
    Wait-Until 60 'the first attempts' { @(Get-Content "$Out/stopped/*.jsonl" -ErrorAction Ignore).Count -ge 4 }
    $null = [Lab.Native]::SetCursorPos(300, 300)
    $run.WaitForExit()
    if ($run.ExitCode -ne 4) { throw "the run ended with $($run.ExitCode)" }
    $did = Restore stopped $false
    if ($did.had -or $did.exit -ne 0 -or $did.has -or $did.said -notlike '*nothing is left to put back*') { throw "wrong: $($did | ConvertTo-Json -Compress)" }
    "nothing was left, exit 0, $($did.ms) ms"
  }
  # Only these two leave something to put back.
  foreach ($move in $false, $true) {
    $name = if ($move) { 'killed-moved' } else { 'killed' }
    Measure-It "after a run that was killed$(if ($move) { ', mouse moved in the first second' })" {
      $run = Start-Run $name 5
      Wait-Until 60 'Pinyin in a test window' {
        $top = [Lab.Native]::GetForegroundWindow()
        [Lab.Native]::TitleOf($top) -like 'cmdime-a-*' -and [Lab.Native]::LayoutOf($top) -eq $layouts.pinyin -and @(Get-Content "$Out/$name/*.jsonl" -ErrorAction Ignore).Count -ge 4
      }
      $run.Kill()
      $run.WaitForExit()
      Pause-For 2000
      # A window that is there all the time tells what was active before and is active after.
      $watcher = Open cmdime-watcher
      try {
        $left_active = (Look $watcher 'before it').inside.layout
        $did = Restore $name $move
        $now_active = (Look $watcher 'after it').inside.layout
      } finally {
        $watcher.StandardInput.WriteLine('{"ask":"quit"}')
      }
      if (-not $did.had) { throw 'the run that was killed left nothing' }
      if ($did.exit -ne 0 -or $did.has) { throw "wrong: $($did | ConvertTo-Json -Compress)" }
      if ($now_active -ne '0x04090409') { throw "wrong: $left_active before and $now_active after" }
      "put back, exit 0, $($did.ms) ms, $left_active before and $now_active after"
    }
  }
}

switch ($Part) {
  'own' { Measure-Own }
  'hosts' { Measure-Hosts }
  'restore' { Measure-Restore }
}
"could not be measured or came out wrong: $script:failed"
exit $script:failed
