# Looks from outside at the internal mode of input methods, Chinese or English, and at what every way to switch does
# to it. Part own uses two windows of the tool. Part hosts reads in the test documents that a self test opens in every
# program, and then writes the mode back in documents that it opens itself in four of them. Part restore runs lab restore
# after a run that ended, one that was stopped and one that was killed. Part away goes from Pinyin back to the US keyboard
# by a message, and presses single keys while Pinyin is active; what was typed afterwards says what became of it. Part
# keys presses single keys in both modes, and lets a message follow such a press at once. The other parts are in gaps.ps1, and
# the program itself is tried by product.ps1.
#
# Only for the cloud desktop. It types and switches without looking for a person, and the tool must not do what it
# tries out here. Nothing of it is a measurement for the protocol.
#
# Every reading goes to OUT/PART.jsonl as it came. The exit code is the number of things that could not be measured or,
# in part restore, that came out wrong. What a switch does to a mode is a finding and no reason to fail.
param(
  [Parameter(Mandatory)] [ValidateSet('own', 'hosts', 'restore', 'away', 'keys', 'unloaded-nothing', 'unloaded-message', 'unloaded-late', 'unloaded-program', 'unloaded-exchanged', 'unloaded-exchanged-message', 'unloaded-exchanged-keys', 'swallowed', 'product')] [string] $Part,
  [Parameter(Mandatory)] [string] $Out,
  [string] $Lab = "$PWD/lab.exe",
  [string] $Protocol = 'windows/lab/PROTOCOL.md',
  [int] $Times = 1,
  [int] $Writes = 1,
  [int[]] $Waits = (0, 50, 200, 1000),
  [int] $Soon = 5,
  [int] $Seen = 5,
  [int] $Limit = 1000,
  [int] $Later = 200,
  [int] $Untouched = 3,
  [int] $Lowly = 3,
  [int] $Rounds = 5
)
$ErrorActionPreference = 'Stop'
# It sends keys without looking for a person, and some parts change the list of input sources. So it starts only on a machine
# that GitHub hosts and throws away afterwards, not on a computer of somebody and not on one that somebody lends to GitHub.
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'this starts only on a machine that GitHub hosts; nothing was done' }
$null = New-Item -ItemType Directory -Force $Out
$journal = "$Out/$Part.jsonl"
$script:failed = 0

#region windows
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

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
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SendMessageTimeoutW")] static extern IntPtr SendForText(IntPtr window, uint message, IntPtr room, StringBuilder text, uint how, uint limit, out IntPtr answer);
    delegate bool Each(IntPtr window, IntPtr value);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr value);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("imm32.dll")] static extern IntPtr ImmGetDefaultIMEWnd(IntPtr window);

    public static uint ProcessOf(IntPtr window) { uint process; GetWindowThreadProcessId(window, out process); return process; }
    public static string TitleOf(IntPtr window) { var text = new StringBuilder(1000); GetWindowTextW(window, text, 1000); return text.ToString(); }
    // The window that shows a test document. Titles are compared here and go nowhere.
    public static IntPtr Find(string mark) {
      var found = IntPtr.Zero;
      EnumWindows((window, value) => { if (IsWindowVisible(window) && TitleOf(window).Contains(mark)) found = window; return found == IntPtr.Zero; }, IntPtr.Zero);
      return found;
    }
    public static bool BannerIsUp() {
      return FindWindowW("STATIC", "  CmdIME lab is typing. Press any key or move the mouse to stop it.") != IntPtr.Zero;
    }

    static IntPtr Focus(IntPtr window) {
      uint process;
      var info = new GuiThread { Size = Marshal.SizeOf(typeof(GuiThread)) };
      return GetGUIThreadInfo(GetWindowThreadProcessId(window, out process), ref info) ? info.Focus : IntPtr.Zero;
    }
    // The control that has the focus. It may belong to another thread than the window around it.
    static IntPtr FocusIn(IntPtr window) { var focus = Focus(window); return focus != IntPtr.Zero ? focus : window; }
    public static long LayoutOf(IntPtr window) {
      uint process;
      return GetKeyboardLayout(GetWindowThreadProcessId(FocusIn(window), out process)).ToInt64() & 0xffffffff;
    }
    // The text of the control that has the focus. Null when there was no answer in time.
    public static string TextOf(IntPtr window) {
      IntPtr length;
      var text = new StringBuilder(2000);
      return SendForText(FocusIn(window), 0xd, new IntPtr(2000), text, 2, 2000, out length) == IntPtr.Zero ? null : text.ToString();
    }
    public static long InputWindowOf(IntPtr window) { return ImmGetDefaultIMEWnd(FocusIn(window)).ToInt64(); }

    // WM_IME_CONTROL. Null when there was no answer in time.
    public static long? Control(long inputWindow, int command, long value) {
      IntPtr answer;
      if (inputWindow == 0) return null;
      var came = SendMessageTimeoutW(new IntPtr(inputWindow), 0x283, new IntPtr(command), new IntPtr(value), 2, 500, out answer);
      return came == IntPtr.Zero ? (long?)null : answer.ToInt64();
    }

    // A mode that is written as soon as a window is back at its input method. Every time is in milliseconds since the
    // window was asked for the layout. Seen holds every change of what it answers, and the writing.
    static readonly Stopwatch clock = new Stopwatch();
    public static readonly List<string> Seen = new List<string>();
    public static string Last, Before, After;
    public static double WrittenAt;
    public static bool Changed;
    public static double Now() { return Math.Round(clock.Elapsed.TotalMilliseconds, 1); }
    static void Until(double time) {
      for (double left; (left = time - clock.Elapsed.TotalMilliseconds) > 0;) Thread.Sleep(left > 20 ? 1 : 0);
    }
    static void Look(IntPtr window) {
      long input = InputWindowOf(window);
      string now = string.Format("0x{0:x8} ({1}, {2})", LayoutOf(window), Control(input, 5, 0), Control(input, 1, 0));
      if (now != Last) Seen.Add(Now() + " ms: " + now);
      Last = now;
    }
    // Says when the window had the layout. Null when it did not get it within five seconds.
    public static double? AskFor(IntPtr window, long layout) {
      Seen.Clear();
      Last = Before = After = null;
      clock.Restart();
      PostMessageW(window, 0x50, IntPtr.Zero, new IntPtr(layout));
      while (LayoutOf(window) != layout) {
        if (clock.ElapsedMilliseconds > 5000) return null;
        Thread.Sleep(0);
      }
      return Now();
    }
    public static void Watch(IntPtr window, double time) {
      while (clock.Elapsed.TotalMilliseconds < time) { Look(window); Thread.Sleep(20); }
    }
    // Reads, writes both numbers whatever was read, and reads again. The answers to the two calls.
    public static long?[] WriteAt(IntPtr window, double time, long open, long conversion) {
      Until(time);
      Look(window);
      Before = Last;
      long input = InputWindowOf(window);
      WrittenAt = Now();
      var answers = new[] { Control(input, 6, open), Control(input, 2, conversion) };
      Seen.Add(Now() + " ms: written");
      Look(window);
      After = Last;
      return answers;
    }
    // The same as soon as the window no longer answers with the mode to write, or once the limit is up. Changed says which.
    public static long?[] WriteOnChange(IntPtr window, double limit, long open, long conversion) {
      double end = clock.Elapsed.TotalMilliseconds + limit;
      for (Changed = false; !Changed && clock.Elapsed.TotalMilliseconds < end;) {
        Look(window);
        long? now = Control(InputWindowOf(window), 5, 0);
        Changed = now.HasValue && (now.Value != 0) != (open != 0);
        if (!Changed) Thread.Sleep(5);
      }
      return WriteAt(window, 0, open, conversion);
    }
    // Says when the window was in front and something in it had the focus.
    public static double? ToFront(IntPtr window) {
      mouse_event(1, 0, 0, 0, IntPtr.Zero);
      SetForegroundWindow(window);
      double begun = clock.Elapsed.TotalMilliseconds;
      while (GetForegroundWindow() != window || Focus(window) == IntPtr.Zero) {
        if (clock.Elapsed.TotalMilliseconds > begun + 5000) return null;
        Thread.Sleep(1);
      }
      return Now();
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
# difference when both were tried, elevated or not and with messages or without. What it starts is not elevated either.
# For csc.exe of Windows, so in C# 5.
$caller_source = @'
using System;
using System.Collections.Generic;
using System.Diagnostics;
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

  [StructLayout(LayoutKind.Sequential)]
  struct GuiThread { public int Size, Flags; public IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret; public int Left, Top, Right, Bottom; }

  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
  [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread, ref GuiThread info);
  [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr what, IntPtr value, uint how, uint limit, out IntPtr answer);
  [DllImport("imm32.dll")] static extern IntPtr ImmGetDefaultIMEWnd(IntPtr window);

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

  static string Control(IntPtr input, int command, long value) {
    IntPtr answer;
    if (input == IntPtr.Zero) return "none";
    var came = SendMessageTimeoutW(input, 0x283, new IntPtr(command), new IntPtr(value), 2, 500, out answer);
    return came == IntPtr.Zero ? "none" : answer.ToInt64().ToString();
  }

  // Reads the mode of a window, writes it, and reads it again, with nothing but the rights of this program.
  static void Write(IntPtr window, long open, long conversion) {
    uint process;
    var info = new GuiThread { Size = Marshal.SizeOf(typeof(GuiThread)) };
    bool known = GetGUIThreadInfo(GetWindowThreadProcessId(window, out process), ref info);
    var input = ImmGetDefaultIMEWnd(known && info.Focus != IntPtr.Zero ? info.Focus : window);
    string before = "(" + Control(input, 5, 0) + ", " + Control(input, 1, 0) + ")";
    string answers = Control(input, 6, open) + " and " + Control(input, 2, conversion);
    Console.WriteLine(before + "|" + answers + "|(" + Control(input, 5, 0) + ", " + Control(input, 1, 0) + ")");
  }

  static void Say(long number) { Console.WriteLine("0x{0:x8}", number & 0xffffffff); }

  // Through the shell, so that nothing it starts keeps the pipes of this program. Says the number of the process.
  static void Begin(string program, string words) {
    try {
      using (var begun = Process.Start(new ProcessStartInfo(program, words) { UseShellExecute = true })) Say(begun == null ? 0 : begun.Id);
    } catch (Exception problem) {
      Console.WriteLine("failed: " + problem.Message.Replace("\r", "").Replace("\n", " "));
    }
  }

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
      if (line != null && line.StartsWith("start\t")) { var words = line.Split('\t'); Begin(words[1], words[2]); continue; }
      if (line != null && line.StartsWith("write\t")) { var words = line.Split('\t'); Write(new IntPtr(long.Parse(words[1])), long.Parse(words[2]), long.Parse(words[3])); continue; }
      switch (line) {
        case null: Thread.Sleep(5); break;
        case "level": Say(Level()); break;
        case "layout": Say(GetKeyboardLayout(0).ToInt64()); break;
        case "us": Say(Activate(manager, 0x409, none, none, 0x04090409, flags)); break;
        case "ru": Say(Activate(manager, 0x419, none, none, 0x04190419, flags)); break;
        case "pinyin": Say(Activate(manager, 0x804, "81d4e9c9-1d3b-41bc-9e6c-4b40bf79e35e", "fa550b04-5ad7-411f-a5ac-ca038ec515d7", 0, flags)); break;
        case "wubi": Say(Activate(manager, 0x804, "6a498709-e00b-4c45-a018-8f9e4081ae40", "82590c13-f4dd-44f4-ba1d-8667246fdf8e", 0, flags)); break;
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

# The page says in its title what its field contains and whether something is being composed.
$page = @'
<!doctype html><meta charset="utf-8"><title>MARKc0:|</title>
<textarea autofocus autocomplete="off" autocorrect="off" spellcheck="false" writingsuggestions="false"
 style="width:90%;height:80vh"></textarea>
<script>
const field = document.querySelector("textarea");
let composing = 0;
const say = () => { document.title = "MARKc" + composing + ":" + encodeURIComponent(field.value) + "|"; };
field.addEventListener("compositionstart", () => { composing = 1; say(); });
field.addEventListener("compositionend", () => { composing = 0; say(); });
field.addEventListener("input", say);
field.focus();
</script>
'@

function Word($text) { if ($text -like '* *') { "`"$text`"" } else { $text } }

# Opens a new and empty test document in one of the four programs, with the words and settings of the tool (apps.rs) and
# like there not elevated. Every document gets a program of its own that was not running before.
$script:opened = 0
function Open-App($name) {
  if (-not $script:program) { throw 'there is no program that opens the others' }
  $mark = "cmdime-a-w$PID-$script:opened-"
  $script:opened++
  $folder = "$([IO.Path]::GetTempPath().TrimEnd('\'))\cmdime-apps\$mark"
  $null = New-Item -ItemType Directory -Force $folder
  $file = "$folder\$mark.txt"
  [IO.File]::WriteAllText($file, '')
  switch ($name) {
    'notepad' { $app, $words = "$env:windir\System32\notepad.exe", (Word $file) }
    'chromium' {
      [IO.File]::WriteAllText("$folder\$mark.html", $page.Replace('MARK', $mark))
      $app = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\msedge.exe').'(default)'.Trim('"')
      $words = (Word "--user-data-dir=$folder\browser"), '--no-first-run', '--no-default-browser-check', '--disable-extensions', '--disable-sync',
        '--force-renderer-accessibility', (Word "file:///$("$folder\$mark.html".Replace('\', '/'))")
    }
    'vscode' {
      $null = New-Item -ItemType Directory -Force "$folder\editor\User"
      $settings = [ordered]@{
        'window.title' = '${activeEditorShort}'; 'files.autoSave' = 'afterDelay'; 'files.autoSaveDelay' = 50; 'files.hotExit' = 'off'
        'files.insertFinalNewline' = $false; 'files.trimTrailingWhitespace' = $false; 'editor.accessibilitySupport' = 'off'
        'editor.quickSuggestions' = $false; 'editor.suggestOnTriggerCharacters' = $false; 'editor.wordBasedSuggestions' = 'off'
        'editor.inlineSuggest.enabled' = $false; 'editor.autoIndent' = 'none'; 'editor.formatOnType' = $false; 'chat.disableAIFeatures' = $true
        'security.workspace.trust.enabled' = $false; 'workbench.startupEditor' = 'none'; 'workbench.enableExperiments' = $false
        'telemetry.telemetryLevel' = 'off'; 'update.mode' = 'none'
      }
      [IO.File]::WriteAllText("$folder\editor\User\settings.json", ($settings | ConvertTo-Json))
      $app = "$env:ProgramFiles\Microsoft VS Code\Code.exe"
      $words = (Word "--user-data-dir=$folder\editor"), (Word "--extensions-dir=$folder\extensions"), '--disable-extensions', '--skip-welcome',
        '--skip-release-notes', '--force-renderer-accessibility', '--new-window', (Word $file)
    }
    'terminal' {
      $app = "$env:LOCALAPPDATA\Microsoft\WindowsApps\wt.exe".Replace('/', '\')
      $words = '-w', $mark, 'new-tab', '--title', $mark, '--suppressApplicationTitle', (Word ([IO.Path]::GetFullPath($Lab))), 'sink', (Word $file)
    }
  }
  $began = [DateTime]::Now
  $starter = Start-Caller $script:program
  try {
    $is = Tell $starter level
    if ($is -ne '0x00002000') { throw "the program that opens the others runs at level $is" }
    $number = Tell $starter "start`t$app`t$($words -join ' ')"
    if ($number -notlike '0x*') { throw "$name did not start: $number" }
  } finally { $starter.StandardInput.WriteLine('quit') }
  for ($n = 0; $n -lt 240; $n++) {
    $top = [Lab.Native]::Find($mark)
    if ($top -ne [IntPtr]::Zero) { return [pscustomobject]@{ name = $name; top = $top; mark = $mark; folder = $folder; file = $file; began = $began; process = [Lab.Native]::ProcessOf($top) } }
    Pause-For 250
  }
  Stop-Tree ([int] $number) $began
  throw "no window of $name showed its test document"
}

# The whole text of a test document. Null when it cannot be read now or something is being composed.
function Read-App($app) {
  switch ($app.name) {
    'lab' { (Ask $app.window read).text }
    'notepad' { [Lab.Native]::TextOf($app.top) }
    'chromium' {
      if ([Lab.Native]::TitleOf($app.top) -match "$([regex]::Escape($app.mark))c0:([^|]*)\|") { [Uri]::UnescapeDataString($Matches[1]) }
    }
    default {
      # The program that writes it has it open.
      try {
        $reader = [IO.StreamReader]::new([IO.File]::Open($app.file, 'Open', 'Read', 'ReadWrite, Delete'))
        try { $reader.ReadToEnd() } finally { $reader.Dispose() }
      } catch [IO.IOException] { }
    }
  }
}

# Never a program that was there before this script opened one.
function Stop-Tree($number, $began) {
  try {
    $process = [Diagnostics.Process]::GetProcessById($number)
    if ($number -gt 4 -and $process.StartTime -ge $began) { $process.Kill($true) }
  } catch { }
}
function Close-App($app) {
  Stop-Tree $app.process $app.began
  for ($n = 0; $n -lt 40 -and [Lab.Native]::Find($app.mark) -ne [IntPtr]::Zero; $n++) { Pause-For 250 }
  Remove-Item $app.folder -Recurse -Force -ErrorAction Ignore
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

$probe = (0x4e, 0x31), (0x49, 0x17), (0x48, 0x23), (0x41, 0x1e), (0x4f, 0x18), (0x20, 0x39)
# Types the probe into the window in front. What comes out says which mode it really was in.
function Type-Probe($window) {
  $top = Top $window
  $before = (Ask $window read).text
  foreach ($key in $probe) {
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

# Asks the input method window to change the mode. The numbers are those that were read before.
function Send-Mode($top, $numbers, $commands) {
  $input_window = [Lab.Native]::InputWindowOf($top)
  $answers = [ordered]@{}
  if ('open' -in $commands) { $answers.open = [Lab.Native]::Control($input_window, $setOpen, [int] [bool] $numbers.open) }
  if ('conversion' -in $commands) { $answers.conversion = [Lab.Native]::Control($input_window, $setConversion, [long] $numbers.conversion) }
  Record @{ cell = $script:cell; step = 'write'; open = $numbers.open; conversion = $numbers.conversion; commands = $commands; answers = $answers }
  if ($answers.Values -contains $null) { throw 'the input method window did not answer' }
  $answers
}
function Write-Mode($window, $numbers, $commands) {
  $null = Send-Mode (Top $window) $numbers $commands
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

# ---- part hosts, the mode written back

# What another process gets to know about a program, once that has stayed the same for two seconds.
function Rest($app, $step) {
  $last, $same = '', 0
  for ($n = 0; $n -lt 60 -and $same -lt 8; $n++) {
    Pause-For 250
    $seen = Outside $app.top
    $now = $seen | ConvertTo-Json -Compress
    $last, $same = $now, $(if ($now -eq $last) { $same + 1 } else { 0 })
  }
  Record @{ cell = $script:cell; step = $step; program = $app.name; front = [Lab.Native]::GetForegroundWindow() -eq $app.top; outside = $seen; rests = $same -ge 8 }
  if ($same -lt 8) { throw "what it answers does not come to rest ($step)" }
  # Without an input method there may be nobody to answer.
  if ($seen.layout -eq '0x08040804' -and ($null -eq $seen.open -or $null -eq $seen.conversion)) { throw "it does not answer ($step)" }
  $seen
}

function Need-Front($app, $step) {
  if ([Lab.Native]::GetForegroundWindow() -ne $app.top) { throw "the test document is not in front ($step)" }
}

function Bring($app, $step) {
  [Lab.Native]::mouse_event(1, 0, 0, 0, 0)
  $null = [Lab.Native]::SetForegroundWindow($app.top)
  $seen = Rest $app $step
  Need-Front $app $step
  $seen
}

# The path that only sends a message.
function Send-To($app, $source) {
  Need-Front $app "to $source"
  $null = [Lab.Native]::PostMessageW($app.top, 0x50, 0, $layouts[$source])
  for ($n = 0; $n -lt 80 -and [Lab.Native]::LayoutOf($app.top) -ne $layouts[$source]; $n++) { Pause-For 125 }
  $seen = Rest $app "message to $source"
  if ($seen.layout -ne ('0x{0:x8}' -f $layouts[$source])) { throw "a message did not switch it to $source" }
  Need-Front $app "to $source"
  $seen
}

# Types the probe, and waits for it longer than an editor was ever seen to take before its file has it. At once means that
# the mode is looked at between the keys. Any means that something else is a finding too.
function Type-Into($app, $before = (Read-App $app), $at_once = $false, $any = $at_once) {
  if ($null -eq $before) { throw 'its text cannot be read' }
  $script:first_key = $null
  foreach ($key in $probe) {
    Need-Front $app 'probe'
    if ($null -eq $script:first_key) { $script:first_key = [Lab.Native]::Now() }
    Press $key[0] $key[1]
    if ($at_once) { [Lab.Native]::Watch($app.top, [Lab.Native]::Now() + 80) } else { Pause-For 80 }
  }
  $typed, $waited = $null, 0
  while ($typed -cnotin '你好', 'nihao ' -and $waited -lt 60) {
    Pause-For 250
    $waited++
    $after = Read-App $app
    $typed = if ($null -ne $after -and $after.StartsWith($before, [StringComparison]::Ordinal)) { $after.Substring($before.Length) }
  }
  Record @{ cell = $script:cell; step = 'probe'; before = $before; after = $after; waits = $waited }
  # Text that cannot be read, or is gone, is no other text. Then nothing was measured.
  if ($null -eq $after) { throw 'its text cannot be read after the probe' }
  if ($null -eq $typed) { throw 'the text from before the probe is not in front of it any more' }
  if ($typed -ceq '你好') { 'Chinese' } elseif ($typed -ceq 'nihao ') { 'English' } elseif ($any) { "neither: $typed" } else { throw "the probe gave something else: $typed" }
}

function Show($seen) { "($($seen.open), $($seen.conversion))" }

function Open-Next($name) {
  if ($script:unopened -ge 3) { throw 'it failed to open three times in a row' }
  $script:unopened++
  Open-App $name
  $script:unopened = 0
}

# A first key that arrives says that the field has the focus and can be read.
function First-Key($app) {
  $null = Bring $app 'newly opened'
  $null = Send-To $app us
  for ($n = 0; $n -lt 3 -and (Read-App $app) -cne 'x'; $n++) {
    Need-Front $app 'first key'
    Press 0x58 0x2d
    for ($wait = 0; $wait -lt 60 -and (Read-App $app) -cne 'x'; $wait++) { Pause-For 250 }
  }
  if ((Read-App $app) -cne 'x') { throw 'a first key did not arrive' }
}

# Everything is new for every time: the program, its document, and Pinyin in the English mode, which Shift selects and
# typing proves. Says what the program answers in that mode, and leaves it in the US layout.
function Leave-English($app) {
  First-Key $app
  $null = Send-To $app pinyin
  for ($n = 1; $true; $n++) {
    Need-Front $app Shift
    Press 0xa0 0x2a
    $null = Rest $app "after Shift, $n"
    if ((Type-Into $app) -eq 'English') { break }
    if ($n -eq 3) { throw 'Shift did not make Pinyin type English' }
  }
  Rest $app 'to remember'
  $null = Send-To $app us
}

# Another window in front, in Pinyin, so that this one is not taken to a layout when it comes back.
function Cover($app, $layout) {
  $null = Look $other 'in front of it'
  $null = Switch-By message $other pinyin
  $now = [Lab.Native]::LayoutOf($app.top)
  if ($now -ne $layouts[$layout]) { throw "it did not stay in $layout behind another window but has 0x$($now.ToString('x8'))" }
}

function Keep-Row($row) {
  Record $row
  $script:rows += [pscustomobject] $row
}

# What a program would do that remembers the mode of a window: ask the window to go back to the input method, wait so many
# milliseconds from the moment it has it, write the mode that it had, and let the person type. Without a wait nothing is
# written, and when the mode changes by itself can be seen. A window behind is asked and written to while it is behind.
# With "seen" the writing waits until the window no longer answers with the mode that it had, or until the limit, and what
# it answers is looked at once more a while later. In one that is "left" another window takes the front as soon as it has
# the input method, and nothing is written before it is in front again.
function Try-Soon($name, $place, $wait) {
  $way = "$name, $place"
  if ($script:in_vain[$way] -ge 3) { throw 'three times in a row the request did not switch it' }
  $app = Open-Next $name
  try {
    $kept = Leave-English $app
    if ($place -eq 'behind') { Cover $app us }
    $before = Read-App $app
    $another = Top $other
    $switched = [Lab.Native]::AskFor($app.top, $layouts.pinyin)
    if ($null -eq $switched) { $script:in_vain[$way]++; throw "the request did not switch it while it was $place" }
    $script:in_vain[$way] = 0
    $answers, $front, $gone, $stayed = $null, $null, $null, $null
    if ($place -eq 'left') {
      $gone = [Lab.Native]::ToFront($another)
      if ($null -eq $gone) { throw 'the other window did not come to the front' }
      [Lab.Native]::Watch($app.top, $gone + 500)
      $front = [Lab.Native]::ToFront($app.top)
      if ($null -eq $front) { throw 'it did not come to the front again' }
    }
    if ($null -eq $wait) {
      [Lab.Native]::Watch($app.top, $switched + 1500)
    } elseif ($wait -eq 'seen') {
      $answers = [Lab.Native]::WriteOnChange($app.top, $Limit, $kept.open, $kept.conversion)
      [Lab.Native]::Watch($app.top, [Lab.Native]::Now() + $Later)
      $stayed = [Lab.Native]::Last
    } else {
      $answers = [Lab.Native]::WriteAt($app.top, $switched + $wait, $kept.open, $kept.conversion)
    }
    if ($place -eq 'behind') {
      $front = [Lab.Native]::ToFront($app.top)
      if ($null -eq $front) { throw 'it did not come to the front again' }
    }
    $typed = Type-Into $app $before $true
    $first_key = $script:first_key
    $end = Rest $app 'at the end'
    $wanted = "0x08040804 $(Show $kept)"
    # What the program answered after it was written to, until the end.
    $seen = @([Lab.Native]::Seen) + "end: $($end.layout) $(Show $end)"
    $from = 0
    while ($from -lt $seen.Count -and $seen[$from] -notlike '* ms: written') { $from++ }
    $back = $null -ne $answers -and [Lab.Native]::After -eq $wanted
    $undone = if ($back) { $seen | Select-Object -Skip ($from + 1) | Where-Object { $_ -notlike "*: $wanted" } | Select-Object -First 1 }
    $row = [ordered]@{
      cell = $script:cell; step = 'result'; program = $name; place = $place; way = $(if ($null -eq $wait) { 'not written' } elseif ($wait -eq 'seen') { 'once it changed' } else { "after $wait ms" })
      kept = Show $kept; switched_ms = $switched; gone_ms = $gone; changed = $(if ($wait -eq 'seen') { [Lab.Native]::Changed }); written_ms = $(if ($answers) { [Lab.Native]::WrittenAt }); front_ms = $front; first_key_ms = $first_key
      before = [Lab.Native]::Before; answers = $answers; after = [Lab.Native]::After; typed = $typed; end = Show $end; seen = $seen
      call_right = $null -ne $answers -and $answers[0] -eq 0 -and $answers[1] -eq 0; back_right = $back
      later = $stayed; later_right = $(if ($stayed) { $stayed -eq $wanted }); undone = $undone
    }
    # In another layout the probe comes out in English whatever the mode is.
    $strayed = $seen | Where-Object { $_ -notlike '*: 0x08040804 *' -and $_ -notlike '* ms: written' } | Select-Object -First 1
    if ($strayed) { Record $row; throw "Pinyin did not stay active: $strayed" }
    Keep-Row $row
    $did = if ($answers) {
      "$(if ($wait -eq 'seen' -and -not [Lab.Native]::Changed) { 'NO CHANGE SEEN, ' })had $([Lab.Native]::Before), wrote at $([Lab.Native]::WrittenAt), answers $($answers[0]) and $($answers[1]), then $([Lab.Native]::After)$(if ($stayed) { ", $Later ms on $stayed" })$(if ($undone) { ", LATER $undone" })"
    } else { $seen -join '; ' }
    "in Pinyin at $switched, $did, first key at $first_key, types $typed"
  } finally { Close-App $app }
}

# The same once the switch has come to rest, but the program that reads and writes is not elevated.
function Try-Lowly($name, $place) {
  $app = Open-Next $name
  try {
    $level = Tell $script:writer level
    if ($level -ne '0x00002000') { throw "the program that writes runs at level $level" }
    $kept = Leave-English $app
    $came = Send-To $app pinyin
    if ($place -eq 'behind') { Cover $app pinyin }
    $said = Tell $script:writer "write`t$([long] $app.top)`t$($kept.open)`t$($kept.conversion)"
    $was, $answers, $is = $said -split '\|'
    $written = Rest $app written
    if ($place -eq 'behind') { $null = Bring $app 'in front again' }
    $typed = Type-Into $app
    $end = Rest $app 'at the end'
    Keep-Row ([ordered]@{
      cell = $script:cell; step = 'result'; program = $name; place = $place; way = 'not elevated'; level = $level
      kept = Show $kept; came = Show $came; before = $was; answers = $answers; after = $is; rested = Show $written; typed = $typed; end = Show $end
      call_right = $answers -eq '0 and 0'
      back_right = $is -eq (Show $kept)
      undone = $(if ($is -eq (Show $kept)) { @((Show $written), (Show $end)) -ne (Show $kept) | Select-Object -First 1 })
    })
    "read $was, answers $answers, then $is, at rest $(Show $written), types $typed"
  } finally { Close-App $app }
}

function Measure-Back {
  $script:caller, $script:program, $script:rows, $script:in_vain = $null, '', @(), @{}
  Measure-It 'the program that opens the others' { $script:program = Build-Caller; 'built' }
  $script:other = Open cmdime-other
  $script:writer = if ($script:program) { Start-Caller $script:program }
  try {
    foreach ($name in 'notepad', 'chromium', 'vscode', 'terminal') {
      $script:unopened = 0
      # One of each in turn, so that a slow quarter of an hour does not meet one of them only.
      for ($time = 1; $time -le ($Soon, $Seen, $Untouched, $Lowly | Measure-Object -Maximum).Maximum; $time++) {
        foreach ($place in 'in front', 'behind') {
          foreach ($wait in $Waits) {
            if ($time -le $Soon) { Measure-It "$name, $place, after $wait ms, $time" { Try-Soon $name $place $wait } }
          }
          if ($time -le $Untouched) { Measure-It "$name, $place, not written, $time" { Try-Soon $name $place $null } }
          if ($time -le $Lowly) { Measure-It "$name, $place, not elevated, $time" { Try-Lowly $name $place } }
        }
        foreach ($place in 'in front', 'left') {
          if ($time -le $Seen) { Measure-It "$name, $place, once it changed, $time" { Try-Soon $name $place seen } }
        }
      }
      foreach ($place in 'in front', 'behind', 'left') {
        $ways = @(if ($place -ne 'left') { @($Waits | ForEach-Object { "after $_ ms" }) + 'not written' + 'not elevated' }) + @(if ($place -ne 'behind') { 'once it changed' })
        foreach ($way in $ways) {
          $of = @($script:rows | Where-Object { $_.program -eq $name -and $_.place -eq $place -and $_.way -eq $way })
          $count = { param($what) @($of | Where-Object $what).Count }
          $asked = switch ($way) { 'not written' { $Untouched } 'not elevated' { $Lowly } 'once it changed' { $Seen } default { $Soon } }
          $keys = @($of | Where-Object first_key_ms | ForEach-Object { $_.first_key_ms } | Sort-Object)
          '{0,-52} {1}' -f "$name, $place, $way, in all", ("measured $($of.Count) of $($asked): call right $(& $count call_right), read back right $(& $count back_right)$(if ($way -eq 'once it changed') { ", still right $Later ms on $(& $count later_right), change seen $(& $count changed)" }), changed later $(& $count undone), " +
            "types English $(& $count { $_.typed -eq 'English' }), Chinese $(& $count { $_.typed -eq 'Chinese' }), neither $(& $count { $_.typed -like 'neither*' })" +
            $(if ($keys) { "; first key at $($keys[0]) to $($keys[-1])" }))
        }
      }
    }
  } finally {
    Measure-It 'a keyboard layout at the end' { $null = Look $other end; $null = Switch-By message $other us; 'selected' }
    $other.StandardInput.WriteLine('{"ask":"quit"}')
    if ($script:writer) { $script:writer.StandardInput.WriteLine('quit') }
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

# ActivateProfile alone between two input methods of one language. Last of all, because it adds one to the machine. The
# answer decides nothing here, so a machine that has only one is no failure.
function Measure-SameLanguage {
  $services = @{ pinyin = '81d4e9c9-1d3b-41bc-9e6c-4b40bf79e35e'; wubi = '6a498709-e00b-4c45-a018-8f9e4081ae40' }
  $name_of = { param($seen) $known = $services.Keys | Where-Object { $seen.inside.service -like "*$($services[$_])*" }; if ($known) { $known } else { $seen.inside.service } }
  $script:caller, $script:program = $null, ''
  Measure-It 'a second Chinese input method' {
    $script:program = Build-Caller
    $add = "`$list = Get-WinUserLanguageList; (`$list | Where-Object LanguageTag -like 'zh-Hans*').InputMethodTips.Add('0804:{$($services.wubi)}{82590c13-f4dd-44f4-ba1d-8667246fdf8e}'); " +
      "Set-WinUserLanguageList `$list -Force; (Get-WinUserLanguageList | Where-Object LanguageTag -like 'zh-Hans*').InputMethodTips -join ' '"
    "the list has now: $(powershell -NoProfile -Command $add)"
  }
  $script:theirs, $script:other = (Open cmdime-theirs), (Open cmdime-other)
  try {
    foreach ($pair in @('pinyin', 'wubi'), @('wubi', 'pinyin')) {
      for ($time = 1; $time -le 3; $time++) {
        $from, $to = $pair
        Measure-It "call alone, $from to $to, $time" {
          $wait_for = { param($source) for ($n = 0; $n -lt 40 -and (& $name_of (Both $theirs waiting)) -ne $source; $n++) { Pause-For 125 }; Settle $theirs; Both $theirs "after the call to $source" }
          Renew-Caller
          $null = Look $theirs begin
          $null = Switch-By message $theirs us
          $called = Tell $script:caller $from
          $begun = & $name_of (& $wait_for $from)
          if ($begun -ne $from) { return "NOT TRIED: the call to $from gave $called, and $begun is active" }
          $behind = & $name_of (Both $other 'before the call')
          $called = Tell $script:caller $to
          $front = & $name_of (& $wait_for $to)
          "gave $called, in front $(if ($front -eq $to) { 'switched' } else { "NOT switched, still $front" }); behind $behind then $(& $name_of (Both $other 'after the call'))"
        }
      }
    }
  } finally {
    $theirs, $other | ForEach-Object { $_.StandardInput.WriteLine('{"ask":"quit"}') }
    if ($script:caller) { $script:caller.StandardInput.WriteLine('quit') }
  }
}

# ---- parts away and keys

# The window of the tool, in the shape of the others.
function Open-Any($name) {
  if ($name -ne 'lab') { return Open-Next $name }
  $window = Open "cmdime-a-own$PID-"
  [pscustomobject]@{ name = $name; top = Top $window; window = $window }
}
function Close-Any($app) {
  if ($app.name -eq 'lab') { $app.window.StandardInput.WriteLine('{"ask":"quit"}') } else { Close-App $app }
}

# Pinyin, newly selected by a message, types Chinese. This is also what comes out when a switch does nothing.
function Begin-Chinese($app) {
  $null = Send-To $app us
  $null = Send-To $app pinyin
  $typed = Type-Into $app
  if ($typed -ne 'Chinese') { throw "Pinyin typed $typed to begin with" }
}

# One switch to the US keyboard, by the message alone, and the probe so many milliseconds after it was sent. "rest" waits
# until the window has said the same for two seconds. That it does not switch is a finding.
function Try-Away($app, $wait) {
  Begin-Chinese $app
  $before = Read-App $app
  Need-Front $app 'the switch'
  $since = [Diagnostics.Stopwatch]::StartNew()
  $sent = [Lab.Native]::PostMessageW($app.top, 0x50, 0, $layouts.us)
  if ($wait -eq 'rest') { $null = Rest $app 'switched' } elseif ($wait) { Pause-For $wait }
  $layout = '0x{0:x8}' -f [Lab.Native]::LayoutOf($app.top)
  $began = $since.Elapsed.TotalMilliseconds
  $typed = Type-Into $app $before $false $true
  $end = Rest $app 'at the end'
  Keep-Row ([ordered]@{
    cell = $script:cell; step = 'result'; program = $app.name; way = "$wait"; sent = $sent
    layout_before = $layout; typing_began_ms = [Math]::Round($began, 1); typed = $typed; layout_after = $end.layout
  })
  "layout $layout after $([Math]::Round($began, 1)) ms, types $typed, at the end $($end.layout)"
}

$single = @{ 'right Shift' = 0xa1, 0x36, 0; 'right Ctrl' = 0xa3, 0x1d, 1; 'left Shift' = 0xa0, 0x2a, 0; 'left Ctrl' = 0xa2, 0x1d, 0 }
function Press-Single($name) {
  $key, $scan, $extended = $single[$name]
  [Lab.Native]::keybd_event($key, $scan, $extended, 0)
  Pause-For 60
  [Lab.Native]::keybd_event($key, $scan, $extended -bor 2, 0)
}

# One press of one key while Pinyin types Chinese, or English. Left Shift is the control: it is known to change the mode.
function Try-Single($app, $name, $english) {
  Begin-Chinese $app
  if ($english) {
    Need-Front $app 'Shift'
    Press 0xa0 0x2a
    $null = Rest $app 'after Shift'
    if ((Type-Into $app) -ne 'English') { throw 'Shift did not make Pinyin type English' }
  }
  $had = Rest $app "before $name"
  $before = Read-App $app
  Need-Front $app $name
  Press-Single $name
  $has = Rest $app "after $name"
  $typed = Type-Into $app $before $false $true
  Keep-Row ([ordered]@{
    cell = $script:cell; step = 'result'; program = $app.name; way = "$name$(if ($english) { ' in English' })"
    had = "$($had.layout) $(Show $had)"; has = "$($has.layout) $(Show $has)"; typed = $typed
  })
  "had $($had.layout) $(Show $had), has $($has.layout) $(Show $has), types $typed"
}

# A message to the other source, sent as soon as the key is up, and the probe at once. Without a key it is the control.
function Try-Tap($app, $name, $to) {
  if ($to -eq 'us') { Begin-Chinese $app } else { $null = Send-To $app us }
  $before = Read-App $app
  Need-Front $app 'the switch'
  if ($name) { Press-Single $name }
  $since = [Diagnostics.Stopwatch]::StartNew()
  $sent = [Lab.Native]::PostMessageW($app.top, 0x50, 0, $layouts[$to])
  $layout = '0x{0:x8}' -f [Lab.Native]::LayoutOf($app.top)
  $began = $since.Elapsed.TotalMilliseconds
  $typed = Type-Into $app $before $false $true
  $end = Rest $app 'at the end'
  Keep-Row ([ordered]@{
    cell = $script:cell; step = 'result'; program = $app.name; way = "$(if ($name) { "$name, " })message to $to"; sent = $sent
    layout_before = $layout; typing_began_ms = [Math]::Round($began, 1); typed = $typed; layout_after = $end.layout
  })
  "layout $layout after $([Math]::Round($began, 1)) ms, types $typed, at the end $($end.layout)"
}

# The ways of a part in their order. One that stands here twice is tried twice in a round.
$tries = [ordered]@{
  'rest' = { Try-Away $args[0] 'rest' }; '200' = { Try-Away $args[0] 200 }; '0' = { Try-Away $args[0] 0 }
  'right Shift' = { Try-Single $args[0] 'right Shift' }; 'right Ctrl' = { Try-Single $args[0] 'right Ctrl' }
  'left Shift' = { Try-Single $args[0] 'left Shift' }; 'left Ctrl' = { Try-Single $args[0] 'left Ctrl' }
  'left Ctrl in English' = { Try-Single $args[0] 'left Ctrl' $true }; 'right Ctrl in English' = { Try-Single $args[0] 'right Ctrl' $true }
  'left Shift in English' = { Try-Single $args[0] 'left Shift' $true }
  'left Ctrl, message to us' = { Try-Tap $args[0] 'left Ctrl' us }; 'right Ctrl, message to pinyin' = { Try-Tap $args[0] 'right Ctrl' pinyin }
  'message to pinyin' = { Try-Tap $args[0] '' pinyin }
}
$ways = @{
  away = 'rest', '200', '0', 'rest', '200', '0', 'right Shift', 'right Ctrl', 'left Shift'
  keys = 'left Ctrl', 'right Ctrl', 'left Shift', 'left Ctrl in English', 'right Ctrl in English', 'left Shift in English',
    'left Ctrl, message to us', 'right Ctrl, message to pinyin', 'message to pinyin'
}

function Measure-Away {
  $script:caller, $script:program, $script:rows, $script:document = $null, '', @(), $null
  Measure-It 'the program that opens the others' { $script:program = Build-Caller; 'built' }
  foreach ($name in 'lab', 'notepad', 'chromium', 'vscode', 'terminal') {
    $script:unopened = 0
    try {
      for ($round = 1; $round -le $Rounds; $round++) {
        # A new document for every round and after everything that could not be measured.
        foreach ($what in $ways[$Part]) {
          $lost = $script:failed
          if (-not $script:document) { Measure-It "$name, a document" { $script:document = Open-Any $name; First-Key $script:document; 'opened' } }
          if ($script:failed -eq $lost) {
            Measure-It "$name, $what, $round" { & $tries[$what] $script:document }
          }
          if ($script:failed -ne $lost -and $script:document) { Close-Any $script:document; $script:document = $null }
        }
        if ($script:document) { Close-Any $script:document; $script:document = $null }
      }
    } finally {
      if ($script:document) { Close-Any $script:document; $script:document = $null }
    }
    foreach ($what in $ways[$Part] | Select-Object -Unique) {
      $of = @($script:rows | Where-Object { $_.program -eq $name -and $_.way -eq $what })
      $count = { param($begins) @($of | Where-Object { $_.typed -like "$begins*" }).Count }
      $asked = $Rounds * @($ways[$Part] | Where-Object { $_ -eq $what }).Count
      $times = @($of | Where-Object typing_began_ms | ForEach-Object { $_.typing_began_ms } | Sort-Object)
      '{0,-52} {1}' -f "$name, $what, in all", ("measured $($of.Count) of $($asked): types English $(& $count English), Chinese $(& $count Chinese), neither $(& $count neither)" +
        $(if ($times) { "; in the US layout before typing $(@($of | Where-Object layout_before -eq '0x04090409').Count), typing began at $($times[0]) to $($times[-1]) ms" }))
    }
  }
}

switch ($Part) {
  'own' { Measure-Own }
  'hosts' { Measure-Hosts; Measure-Back }
  'restore' { Measure-Restore; Measure-SameLanguage }
  { $_ -in 'away', 'keys' } { Measure-Away }
  { $_ -like 'unloaded-*' } { . "$PSScriptRoot/gaps.ps1"; . "$PSScriptRoot/product.ps1"; Measure-Unloaded }
  'swallowed' { . "$PSScriptRoot/gaps.ps1"; . "$PSScriptRoot/product.ps1"; Measure-Swallowed }
  'product' { . "$PSScriptRoot/gaps.ps1"; . "$PSScriptRoot/product.ps1"; Measure-Product }
}
"could not be measured or came out wrong: $script:failed"
exit $script:failed
