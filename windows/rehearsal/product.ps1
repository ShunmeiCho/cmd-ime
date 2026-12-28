# The program itself on the cloud desktop. Before every single try typing proves what the document begins with. Then the
# keys go in from outside, by their scan codes, so they reach the program through its own keyboard hook and nowhere else,
# and what is typed afterwards says what came of it. Every key is held back when the window, the field or the document is
# no longer the one it is meant for. Loaded by modes.ps1, like gaps.ps1, whose functions it uses.
#
# How often a switch is right is said by the ways named "tap" alone, with the program that is released: from one source to
# the other, and typing has just proved the one before. Every other way and every other cell is about one thing of its own
# and names what it has to see; where nothing is demanded it says "only measured". A way that begins with "watch" is one in
# which somebody else switches and the program only has to say so. A dead tap is one of a key that is to do nothing.
#
# Beside lab.exe there have to be winime.exe and winimectl.exe in the folder product. They are the ones that would be
# released. The folder product/stall has a build whose own callback can be made to sleep and whose hook can be taken away.
# It is only used for what happens when Windows passes the hook over or removes it.
#
# Before all that each of the four other programs is opened and closed once, without a key. That is no try: it is written to
# prepare.jsonl alone, and what is missing among the tries is missing whether it went well or not.

# The same as in modes.ps1, for somebody who loads this file without it and calls one of its functions.
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'this starts only on a machine that GitHub hosts; nothing was done' }

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using Microsoft.Win32;

namespace Lab {
  // When what Windows keeps about the input sources changes, each place for itself, in the time that the log has.
  public static class Moments {
    public static ManualResetEvent Any;
    public static List<string> Seen;
    static Thread watcher;
    static volatile bool ends;

    static string Read(string path) {
      try {
        using (var key = Registry.CurrentUser.OpenSubKey(path)) {
          if (key == null) return "none";
          var text = new StringBuilder();
          foreach (var name in key.GetValueNames()) {
            var value = key.GetValue(name);
            text.Append(name).Append('=').Append(value is string[] ? string.Join(" ", (string[])value) : Convert.ToString(value)).Append(';');
          }
          foreach (var name in key.GetSubKeyNames()) text.Append(name).Append('{').Append(Read(path + "\\" + name)).Append('}');
          return text.ToString();
        }
      } catch (Exception) { return "it is being changed"; }
    }
    public static void Begin(string[] places) {
      Any = new ManualResetEvent(false);
      Seen = new List<string>();
      ends = false;
      var before = Array.ConvertAll(places, Read);
      watcher = new Thread(() => {
        while (!ends) {
          for (int n = 0; n < places.Length; n++) {
            if (before[n] == null || Read(places[n]) == before[n]) continue;
            before[n] = null;
            lock (Seen) Seen.Add(DateTime.UtcNow.ToString("o") + " " + places[n]);
            Any.Set();
          }
          Thread.Sleep(1);
        }
      });
      watcher.Start();
    }
    public static string[] End() {
      ends = true;
      watcher.Join();
      return Seen.ToArray();
    }
  }

  public static class Product {
    [DllImport("user32.dll", SetLastError = true)] static extern uint SendInput(uint count, ref Input input, int size);
    [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread, ref Gui info);
    [DllImport("user32.dll")] static extern void mouse_event(uint what, int x, int y, int data, IntPtr extra);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Area area);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string kind, string title);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern uint RegisterWindowMessageW(string name);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr window, uint message, IntPtr what, IntPtr value);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr window, StringBuilder text, int room);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, IntPtr none);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out int process);
    [DllImport("user32.dll")] static extern IntPtr GetKeyboardLayout(uint thread);
    [DllImport("user32.dll")] static extern bool SystemParametersInfoW(uint what, uint number, out IntPtr value, uint how);
    [DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint access, bool inherit, int thread);
    [DllImport("kernel32.dll")] static extern int SuspendThread(IntPtr thread);
    [DllImport("kernel32.dll")] static extern int ResumeThread(IntPtr thread);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, int process);
    [DllImport("advapi32.dll")] static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
    [DllImport("advapi32.dll")] static extern bool GetTokenInformation(IntPtr token, int what, IntPtr into, int room, out int length);
    [DllImport("advapi32.dll")] static extern IntPtr GetSidSubAuthorityCount(IntPtr sid);
    [DllImport("advapi32.dll")] static extern IntPtr GetSidSubAuthority(IntPtr sid, uint which);
    [DllImport("shell32.dll")] static extern int Shell_NotifyIconGetRect(ref IconName icon, out Area area);
    [StructLayout(LayoutKind.Sequential)] struct Area { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] struct IconName { public int Size; public IntPtr Window; public uint Number; public Guid Unused; }
    [StructLayout(LayoutKind.Sequential)] struct Gui { public int Size, Flags; public IntPtr Active, Focus, Capture, Menu, Moved, Caret; public Area Where; }
    [StructLayout(LayoutKind.Explicit, Size = 40)] struct Input {
      [FieldOffset(0)] public uint Kind;
      [FieldOffset(10)] public ushort Scan;
      [FieldOffset(12)] public uint How;
    }

    // One movement of a key by its scan code alone, as from a keyboard: 1 is an extended key, 2 a release.
    static void Move(int scan, uint how) {
      var input = new Input { Kind = 1, Scan = (ushort)scan, How = how | 8 };
      if (SendInput(1, ref input, Marshal.SizeOf(typeof(Input))) != 1) throw new Exception("Windows did not take a key: error " + Marshal.GetLastWin32Error());
    }
    // The control that has the focus in a window.
    public static IntPtr FocusOf(IntPtr window) {
      var info = new Gui { Size = Marshal.SizeOf(typeof(Gui)) };
      return GetGUIThreadInfo(GetWindowThreadProcessId(window, IntPtr.Zero), ref info) ? info.Focus : IntPtr.Zero;
    }

    static string TextOf(IntPtr window) {
      var text = new StringBuilder(500);
      GetWindowTextW(window, text, 500);
      return text.ToString();
    }
    static string NameOf(IntPtr window) {
      int number;
      GetWindowThreadProcessId(window, out number);
      try { return Process.GetProcessById(number).ProcessName; } catch (ArgumentException) { return "a program that is gone"; }
    }

    // Why the next key must not go out, and nothing when it may. It is the same for Win and Space: the list of the input
    // sources that Windows shows then does not take the front.
    static string Objection(IntPtr window, IntPtr focus, string mark) {
      if (window == IntPtr.Zero) return null;
      var front = GetForegroundWindow();
      if (front == IntPtr.Zero) return "no window is in front";
      if (front != window) return "a window of " + NameOf(front) + " is in front";
      if (FocusOf(window) != focus) return "another field has the focus";
      return string.IsNullOrEmpty(mark) || TextOf(window).Contains(mark) ? null : "it shows another document";
    }

    public static double[] Sent, Took;
    // Sends every key at its time. Below zero it is the mouse: a button down, a button up, one step of the wheel. With a
    // window each of them only goes out while that has the front, the focus is where it was and the title names the test
    // document; else every key and the button are let go and nothing more is sent.
    public static void Play(double[] times, int[] keys, int[] scans, uint[] how, IntPtr window, IntPtr focus, string mark) {
      var down = new List<int[]>();
      bool isPressed = false;
      var clock = Stopwatch.StartNew();
      Sent = new double[times.Length];
      Took = new double[times.Length];
      for (int n = 0; n < times.Length; n++) {
        for (double left; (left = times[n] - clock.Elapsed.TotalMilliseconds) > 0;) { if (left > 20) Thread.Sleep(1); else Thread.SpinWait(50); }
        var objection = Objection(window, focus, mark);
        if (objection != null) {
          foreach (var key in down) Move(key[0], (uint)key[1] | 2);
          if (isPressed) mouse_event(4, 0, 0, 0, IntPtr.Zero);
          throw new Exception(objection + " after " + n + " of " + times.Length + " movements, and nothing more was sent");
        }
        Sent[n] = Math.Round(clock.Elapsed.TotalMilliseconds, 1);
        if (keys[n] >= 0) {
          Move(scans[n], how[n]);
          int scan = scans[n], side = (int)how[n] & 1;
          down.RemoveAll(key => key[0] == scan && key[1] == side);
          if ((how[n] & 2) == 0) down.Add(new[] { scan, side });
        } else if (keys[n] == -3) mouse_event(0x800, 0, 0, 120, IntPtr.Zero);
        else {
          isPressed = keys[n] == -1;
          mouse_event(isPressed ? 2u : 4u, 0, 0, 0, IntPtr.Zero);
        }
        Took[n] = Math.Round(clock.Elapsed.TotalMilliseconds - Sent[n], 1);
      }
    }
    // To the right, where a click puts the cursor behind the text, but still in the field of the page.
    public static void PointInto(IntPtr window) {
      Area area;
      if (!GetWindowRect(window, out area)) throw new Exception("the window has no place");
      SetCursorPos(area.Left + (area.Right - area.Left) * 85 / 100, area.Top + (area.Bottom - area.Top) * 3 / 4);
    }
    public static IntPtr Main() { return FindWindowW("WinIME", null); }
    public static IntPtr Taskbar() { return FindWindowW("Shell_TrayWnd", null); }
    // What the taskbar sends to every window when it is new, and also when only the scale of the screen has changed.
    public static void AnnounceTaskbar() { PostMessageW(Main(), RegisterWindowMessageW("TaskbarCreated"), IntPtr.Zero, IntPtr.Zero); }
    // The middle of the icon in the taskbar.
    public static int[] IconAt() {
      var icon = new IconName { Window = Main(), Number = 1 };
      icon.Size = Marshal.SizeOf(icon);
      Area area;
      var said = Shell_NotifyIconGetRect(ref icon, out area);
      if (said != 0) throw new Exception("the shell does not say where the icon is: 0x" + said.ToString("x"));
      return new[] { (area.Left + area.Right) / 2, (area.Top + area.Bottom) / 2 };
    }
    public static void Quit() { PostMessageW(Main(), 0x10, IntPtr.Zero, IntPtr.Zero); }

    // What the indicator says, and nothing while it is not to be seen.
    public static string Indicator() {
      var window = FindWindowW("WinIME.Indicator", null);
      return window == IntPtr.Zero || !IsWindowVisible(window) ? "" : TextOf(window);
    }
    // Every change of that, and since when in milliseconds. With a window also when its layout became another one, below
    // zero as long as it has not.
    public static List<string> Said = new List<string>();
    public static List<double> SaidAt = new List<double>();
    public static double ChangedAt;
    public static void WatchIndicator(double milliseconds) { WatchIndicator(milliseconds, IntPtr.Zero); }
    public static void WatchIndicator(double milliseconds, IntPtr window) {
      Said.Clear();
      SaidAt.Clear();
      ChangedAt = -1;
      var last = "";
      var thread = GetWindowThreadProcessId(window, IntPtr.Zero);
      var had = GetKeyboardLayout(thread);
      for (var clock = Stopwatch.StartNew(); clock.Elapsed.TotalMilliseconds < milliseconds; Thread.Sleep(5)) {
        if (ChangedAt < 0 && GetKeyboardLayout(thread) != had) ChangedAt = Math.Round(clock.Elapsed.TotalMilliseconds);
        var now = Indicator();
        if (now != last) { Said.Add(now); SaidAt.Add(Math.Round(clock.Elapsed.TotalMilliseconds)); }
        last = now;
      }
    }

    // Every text it shows while something else goes on.
    static Thread looker;
    static volatile bool looks;
    static List<string> texts;
    public static void BeginLook() {
      texts = new List<string>();
      looks = true;
      looker = new Thread(() => {
        for (; looks; Thread.Sleep(5)) { var now = Indicator(); if (now != "" && !texts.Contains(now)) texts.Add(now); }
      });
      looker.Start();
    }
    public static string[] EndLook() {
      looks = false;
      looker.Join();
      return texts.ToArray();
    }

    // Threads that do nothing until they are let go. The time critical one of the program is that of its hook.
    static readonly List<IntPtr> held = new List<IntPtr>();
    public static void Hold(int[] threads) {
      foreach (var number in threads) {
        // One that answered a command may be over by now.
        var thread = OpenThread(2, false, number);
        if (thread != IntPtr.Zero && SuspendThread(thread) >= 0) held.Add(thread);
      }
      if (held.Count == 0) throw new Exception("no thread could be held up");
    }
    public static void LetGo() {
      foreach (var thread in held) { ResumeThread(thread); CloseHandle(thread); }
      held.Clear();
    }
    // The same on its own, so many milliseconds from now and for so many.
    public static void HoldLater(int number, int after, int time) {
      // Should it fail, Windows does not wait for the keys, and that is looked at.
      var holder = new Thread(() => { Thread.Sleep(after); try { Hold(new[] { number }); } catch (Exception) { } Thread.Sleep(time); LetGo(); });
      holder.Start();
    }

    // The integrity level: 0x2000 is medium, 0x3000 is high.
    public static int LevelOf(int number) {
      IntPtr token;
      int length;
      var process = OpenProcess(0x1000, false, number);
      var room = Marshal.AllocHGlobal(256);
      try {
        if (!OpenProcessToken(process, 8, out token)) throw new Exception("the rights of a process cannot be read");
        bool known = GetTokenInformation(token, 25, room, 256, out length);
        CloseHandle(token);
        if (!known) throw new Exception("the level of a process cannot be read");
        var sid = Marshal.ReadIntPtr(room);
        return Marshal.ReadInt32(GetSidSubAuthority(sid, (uint)Marshal.ReadByte(GetSidSubAuthorityCount(sid)) - 1));
      } finally { Marshal.FreeHGlobal(room); CloseHandle(process); }
    }
    public static long DefaultLayout() {
      IntPtr layout;
      return SystemParametersInfoW(0x59, 0, out layout, 0) ? layout.ToInt64() & 0xffffffff : 0;
    }
  }
}
'@
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase

# Instead of the one of modes.ps1. Every line says which program it is about, by the name it has in versions.json: the one
# that is released, or the one that can be made to sleep.
$script:program_file = 'none yet'
function Record($what) {
  $line = [ordered]@{ time = [DateTime]::UtcNow.ToString('o') }
  foreach ($key in $what.Keys) { $line[$key] = $what[$key] }
  $line.build = $script:program_file
  Add-Content $journal ($line | ConvertTo-Json -Compress -Depth 6) -Encoding utf8
}

# Instead of the one of modes.ps1: the window, the field and the document have to be those that were there at first, and the
# keys that follow go to no others.
function Need-Front($app, $step) {
  if ([Lab.Native]::GetForegroundWindow() -ne $app.top) { throw "the test document is not in front ($step)" }
  $focus = [Lab.Product]::FocusOf($app.top)
  if (-not $app.PSObject.Properties['focus']) {
    if ($focus -eq [IntPtr]::Zero) { throw "nothing in the test document has the focus ($step)" }
    $app | Add-Member focus $focus
  }
  if ($focus -ne $app.focus) { throw "another field has the focus ($step)" }
  if ($app.mark -and -not [Lab.Native]::TitleOf($app.top).Contains($app.mark)) { throw "it shows another document ($step)" }
  $script:target = $app.top, $focus, $app.mark
}
# Every key of the parts that change the list goes through here. After the mark only those do that Restore-Entry sends, whoever
# asks and whatever is set: this looks at who calls.
function Play($steps, $target = $script:target) {
  if ($script:is_broken -and 'Restore-Entry' -notin (Get-PSCallStack).FunctionName) { Stop-When-Broken }
  [Lab.Product]::Play([double[]] ($steps | ForEach-Object { $_[0] }), [int[]] ($steps | ForEach-Object { $_[1][0] }),
    [int[]] ($steps | ForEach-Object { $_[1][1] }), [uint32[]] ($steps | ForEach-Object { $_[1][2] }), $target[0], $target[1], $target[2])
}
# For a key that is let go, whatever window it is in.
$anywhere = [IntPtr]::Zero, [IntPtr]::Zero, ''
function Press($key, $scan) { Play ((0, ($key, $scan, 0)), (0, ($key, $scan, 2))) }
# Instead of the one of gaps.ps1, whose keys go out whatever is in front.
function Press-WinSpace($reached) {
  for ($n = 1; $n -le 14; $n++) {
    Need-Front $script:watched 'Win and Space'
    $steps = @(, (0, (0x5b, 0x5b, 1)))
    for ($press = 0; $press -le [Math]::Max(0, $n - 7); $press++) { $steps += (($press * 50 + 50), (0x20, 0x39, 0)), (($press * 50 + 50), (0x20, 0x39, 2)) }
    Play ($steps + @(, (($press * 50 + 50), (0x5b, 0x5b, 3))))
    Pause-For 1500
    if (& $reached) {
      Record @{ cell = $script:cell; step = 'Win and Space'; presses = $n }
      return $n
    }
  }
  throw 'Win and Space did not get to the source that was wanted'
}

# A taskbar that is elevated takes no icon from a program that is not. On the cloud desktop it is, so there the program is
# elevated for once, and only to look at the icon.
$script:has_icon = $false

# The shell puts the icon of a new program out of sight. This does what the switch for it in the settings does.
function Show-Icon {
  for ($n = 0; $n -lt 40; $n++) {
    $entry = Get-ChildItem 'HKCU:\Control Panel\NotifyIconSettings' -ErrorAction Ignore | Where-Object { $_.GetValue('ExecutablePath') -like '*\winime.exe' }
    if ($entry) { $entry | ForEach-Object { Set-ItemProperty $_.PSPath IsPromoted 1 }; return "in sight; the settings of Windows call it $(@($entry | ForEach-Object { "'$($_.GetValue('InitialTooltip'))'" }) -join ', ')" }
    Pause-For 250
  }
  throw 'the shell has no entry for its icon'
}
# What the shell says of the icon: its tip, which is the name of the source, and more when something is off. Before the
# present tip Windows puts the one that the icon had when it came into sight, should they differ. For somebody who has just
# put it there that is a source, and from the next start of the program on it is the name of the program.
function Read-Icon {
  $x, $y = [Lab.Product]::IconAt()
  $bar = [Windows.Automation.AutomationElement]::FromHandle([Lab.Product]::Taskbar())
  $is_icon = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::AutomationIdProperty, 'NotifyItemIcon')
  $there = @($bar.FindAll('Descendants', $is_icon) | ForEach-Object { $_.Current } | Where-Object { $_.BoundingRectangle.Contains($x, $y) })
  if ($there.Count -ne 1) { throw "$($there.Count) icons are at $x, $y" }
  Record @{ cell = $script:cell; step = 'icon'; name = $there[0].Name }
  $there[0].Name
}
# With nothing before the name but that of the program.
function Test-Icon($said, $name) { $said -cin $name, "WinIME $name" }
function Measure-Icon($elevated) {
  Measure-It 'its icon is put in sight' {
    $sight = Show-Icon
    Pause-For 3000
    $null = Bring $script:elsewhere 'the icon in sight'
    $icons = foreach ($source in 'us', 'pinyin') { $null = Send-To $script:elsewhere $source; Pause-For 600; Read-Icon }
    # Nothing but the name, or before it the one that it had when it came into sight: that of the program or of the other source.
    $us, $pinyin = $names_of.us, $names_of.pinyin
    Need (($icons[0] -cin $us, "WinIME $us", "$pinyin $us") -and ($icons[1] -cin $pinyin, "WinIME $pinyin", "$us $pinyin")) "it is called $($icons -join ', ')"
    "$sight; until the program starts again it is called $($icons -join ', ')"
  }
  Measure-It 'its icon after the next start' { $null = Stop-Product; $null = Start-Product $elevated; Pause-For 3000; Test-Icons }
}

$sides = @{ left = 0xa2, 0x1d, 0, 'us'; right = 0xa3, 0x1d, 1, 'pinyin' }
$types_as = @{ us = 'nihao '; pinyin = '你好' }
$slots = @{ us = 'english'; pinyin = 'chinese' }
# As the program lists them. They are in the language of Windows.
$names_of = @{ us = ''; pinyin = '' }
$log_file = "$env:LOCALAPPDATA/WinIME/log.txt"
$settings_file = "$env:APPDATA/WinIME/config.json"

function Need($condition, $what) { if (-not $condition) { throw $what } }
function Other-Than($source) { if ($source -eq 'us') { 'pinyin' } else { 'us' } }
function Read-Log { @(Get-Content $log_file -Encoding utf8 -ErrorAction Ignore) }
function Count-Log($text) { @(Read-Log | Where-Object { $_ -like "*$text*" }).Count }

# What a command prints and its exit code. It has no window, so the one in front stays there.
function Ask-Program {
  $start = [Diagnostics.ProcessStartInfo]::new("$script:folder\winimectl.exe")
  $args | ForEach-Object { $start.ArgumentList.Add($_) }
  $start.RedirectStandardOutput = $start.RedirectStandardError = $start.CreateNoWindow = $true
  $start.StandardOutputEncoding = $start.StandardErrorEncoding = [Text.UTF8Encoding]::new($false)
  $run = [Diagnostics.Process]::Start($start)
  $told = $run.StandardOutput.ReadToEndAsync(), $run.StandardError.ReadToEndAsync()
  # It is asked while the list of input sources is another one too, so nobody waits for it without a limit.
  if (-not $run.WaitForExit(20000)) { $run.Kill(); throw "winimectl $args did not end within 20 s" }
  $said = $told[0].Result + $told[1].Result
  Record @{ cell = $script:cell; step = 'command'; words = "$args"; exit = $run.ExitCode; said = $said }
  [pscustomobject]@{ code = $run.ExitCode; text = $said.TrimEnd() }
}
function In-One-Line($text) { $text -replace '\r?\n', ' | ' }
function Keys-Seen { if ((Ask-Program status).text -match '(\d+) keys seen') { [int] $Matches[1] } else { throw 'it does not say how many keys it saw' } }

# Started like every program that is typed into, not elevated.
function Start-Medium($program, $words) {
  $starter = Start-Caller $script:program
  try { $number = Tell $starter "start`t$program`t$words" } finally { $starter.StandardInput.WriteLine('quit') }
  if ($number -notlike '0x*') { throw "it did not start: $number" }
  [int] $number
}
function Start-Product($elevated) {
  $file = "$script:folder\winime.exe"
  $script:program_file = if ($script:folder -like '*\stall') { 'stall/winime.exe' } else { 'winime.exe' }
  $number = if ($elevated) { (Start-Process $file -PassThru).Id } else { Start-Medium $file '' }
  for ($n = 0; $n -lt 40; $n++) {
    if ([Lab.Product]::Main() -ne [IntPtr]::Zero -and (Ask-Program status).text -like '*hook: installed*') { return $number }
    Pause-For 250
  }
  throw 'it does not say that its hook is installed'
}
function Stop-Product {
  $process = Get-Process winime -ErrorAction Ignore
  if (-not $process) { throw 'it was not running' }
  $null = $process.Handle
  [Lab.Product]::Quit()
  if (-not $process.WaitForExit(5000)) { $process.Kill(); throw 'it did not end when it was asked to' }
  Need ($process.ExitCode -eq 0) "it ended with exit code $($process.ExitCode)"
  'ended with exit code 0'
}

# Which Windows, and which programs with their versions and checksums.
function Save-Versions($file) {
  $about = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
  $edge = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\msedge.exe').'(default)'.Trim('"')
  $files = "$env:windir\System32\notepad.exe", $edge, "$env:ProgramFiles\Microsoft VS Code\Code.exe",
    "$env:LOCALAPPDATA\Microsoft\WindowsApps\WindowsTerminal.exe", $Lab, "$PWD\product\winime.exe", "$PWD\product\winimectl.exe",
    "$PWD\product\stall\winime.exe", "$PWD\product\stall\winimectl.exe"
  $versions = [ordered]@{
    place = if ($env:GITHUB_ACTIONS) { 'cloud' } else { 'real machine' }
    windows = "$($about.ProductName) $($about.DisplayVersion), build $($about.CurrentBuild).$($about.UBR)"
    each_window_has_its_own_source = [Lab.Gaps]::EachWindow()
    programs = @($files | ForEach-Object { [ordered]@{ file = "$(if ($_ -like '*\stall\*') { 'stall/' })$(Split-Path $_ -Leaf)"; version = (Get-Item $_).VersionInfo.FileVersion; sha256 = (Get-FileHash $_).Hash.ToLower() } })
  }
  $versions | ConvertTo-Json -Depth 4 | Set-Content $file -Encoding utf8
  "$($versions.place), $($versions.windows); $(($versions.programs | ForEach-Object { "$($_.file) $($_.version) $($_.sha256.Substring(0, 8))" }) -join ', ')"
}

# The layout of the window in front. Null when there is none: asked about no window, Windows gives the layout of this script.
function Get-FrontLayout { $front = [Lab.Native]::GetForegroundWindow(); if ($front -ne [IntPtr]::Zero) { '0x{0:x8}' -f [Lab.Native]::LayoutOf($front) } }
# What must be the same before and after: the input sources, the one a new program begins with, the one of the window in
# front, and what starts together with Windows.
function Take-Snapshot($file) {
  $values = { param($key) if (Test-Path $key) { $it = Get-Item $key; $it.GetValueNames() | Sort-Object | ForEach-Object { "$_ = $($it.GetValue($_) -join ' ')" } } }
  $person = 'HKCU:\Control Panel\International\User Profile'
  $languages = @(Get-ChildItem $person -ErrorAction Ignore | ForEach-Object { $name = $_.PSChildName; & $values $_.PSPath | ForEach-Object { "$name, $_" } })
  $folders = [Environment]::GetFolderPath('Startup'), [Environment]::GetFolderPath('CommonStartup')
  $runs = foreach ($root in 'HKCU:', 'HKLM:') { foreach ($name in 'Run', 'RunOnce') { "$root\Software\Microsoft\Windows\CurrentVersion\$name" } }
  $snapshot = [ordered]@{
    enabled = @(& $values 'HKCU:\Keyboard Layout\Preload') + @(& $values 'HKCU:\Keyboard Layout\Substitutes') + @(& $values $person) + $languages
    default = '0x{0:x8}' -f [Lab.Product]::DefaultLayout()
    current = Get-FrontLayout
    startup = @($runs | ForEach-Object { & $values $_ }) + @($folders | Where-Object { $_ } | ForEach-Object { Get-ChildItem $_ -Force -ErrorAction Ignore } | ForEach-Object Name)
    processes = @(Get-Process winime -ErrorAction Ignore | ForEach-Object Id)
  }
  $snapshot | ConvertTo-Json | Set-Content $file -Encoding utf8
  $snapshot
}

# The document has this source, and what is typed now shows it. What an earlier try has shown does not count.
$language_of = @{ us = 'English'; pinyin = 'Chinese' }
function Begin-With($app, $source) {
  Need-Front $app 'to begin with'
  if ([Lab.Native]::LayoutOf($app.top) -eq $layouts[$source] -and (Type-Any $app) -eq $language_of[$source]) { return }
  $null = Send-To $app (Other-Than $source)
  $null = Send-To $app $source
  $typed = Type-Into $app
  if ($typed -ne $language_of[$source]) { throw "it typed $typed to begin with" }
}

# A way: what is done with which Ctrl key, and how long after it the first letter comes.
function Get-Script($what, $side, $gap) {
  $key, $scan, $extended, $null = $sides[$side]
  $down, $up = @($key, $scan, $extended), @($key, $scan, ($extended -bor 2))
  $steps = switch ($what) {
    { $_ -in 'tap', 'again', 'dead tap' } { (0, $down), (60, $up) }
    'Ctrl and C' { (0, $down), (60, (0x43, 0x2e, 0)), (100, (0x43, 0x2e, 2)), (160, $up) }
    'Ctrl let go before C' { (0, $down), (60, (0x43, 0x2e, 0)), (100, $up), (160, (0x43, 0x2e, 2)) }
    'click' { (0, $down), (80, (-1, 0, 0)), (120, (-2, 0, 0)), (180, $up) }
    'wheel' { (0, $down), (80, (-3, 0, 0)), (160, $up) }
    'fast click' { (0, $down), (2, (-1, 0, 0)), (30, (-2, 0, 0)), (60, $up) }
    # Windows repeats a key that is held; sent keys have to be repeated here.
    'held' { , (0, $down); for ($at = 500; $at -lt 3000; $at += 33) { , ($at, $down) }; , (3000, $up) }
    'letter let go' { (0, (0x4a, 0x24, 0)), (60, $down), (120, (0x4a, 0x24, 2)), (160, $up) }
  }
  $at = $steps[-1][0] + $gap
  if ($gap -ge 0) {
    foreach ($letter in $probe) {
      $steps += ($at, ($letter[0], $letter[1], 0)), (($at + 30), ($letter[0], $letter[1], 2))
      $at += 80
    }
  }
  # The release of one letter may come after the press of the next one.
  $steps | Sort-Object { $_[0] } -Stable
}

# With something that is started right before the keys.
function Try-Keys($app, $way, $first) {
  $what, $side, $gap = $way -split ', '
  $to = $sides[$side][3]
  $from = if ($what -eq 'again') { $to } else { Other-Than $to }
  $expected = if ($what -in 'tap', 'again', 'letter let go') { $to } else { $from }
  Begin-With $app $from
  $before = Read-App $app
  if ($null -eq $before) { throw 'its text cannot be read' }
  if ($what -like '*click') { [Lab.Product]::PointInto($app.top) }
  $steps = Get-Script $what $side ([int] $gap)
  Need-Front $app 'the keys'
  if ($first) { & $first }
  Play $steps
  $sent = [Lab.Product]::Sent
  # A letter that was typed before the switch may be there or not.
  $is_right = if ($what -eq 'letter let go') { { "$($args[0])".EndsWith($types_as[$expected], [StringComparison]::Ordinal) } } else { { $args[0] -ceq $types_as[$expected] } }
  $typed = Type-Keys $app @() $before $is_right
  Need-Front $app 'after the keys'
  $right = [bool] (& $is_right $typed)
  $layout = '0x{0:x8}' -f [Lab.Native]::LayoutOf($app.top)
  Keep-Row ([ordered]@{
    cell = $script:cell; step = 'result'; program = $app.name; way = $way; from = $from; expected = $types_as[$expected]
    typed = $typed; right = $right; layout = $layout; sent = $sent
  })
  "$(if ($right) { 'right' } else { 'WRONG' }): '$typed', $layout"
}

# One switch, and whether everything that names the source afterwards names the one that is then typed in: the indicator,
# the icon and the command. Nothing is shown for Win and Space but the icon.
function Try-Look($app, $way) {
  $what, $to = ($way -replace '^(look|watch): ') -split ' to '
  Begin-With $app (Other-Than $to)
  Need-Front $app 'the switch'
  $said = $null
  if ($what -eq 'tap') {
    Play (Get-Script tap $(if ($to -eq 'us') { 'left' } else { 'right' }) -1)
  } elseif ($what -eq 'command') {
    $said = Ask-Program switch $slots[$to]
    if ($said.code -ne 0) { throw "the command says $($said.text)" }
  } else {
    $script:watched = $app
    $null = Press-WinSpace { [Lab.Native]::LayoutOf($app.top) -eq $layouts[$to] }
  }
  [Lab.Product]::WatchIndicator(700)
  $shown = @([Lab.Product]::Said)
  $icon = $null
  for ($n = 0; $script:has_icon -and $n -lt 8; $n++) { $icon = Read-Icon; if (Test-Icon $icon $names_of[$to]) { break }; Pause-For 125 }
  $now = (Ask-Program current).text
  Need-Front $app 'after the looks'
  $typed = Type-Any $app
  $wrong = @(
    if ($typed -ne $language_of[$to]) { 'the text' }
    if ("$shown" -cne $(if ($what -eq 'Win and Space') { '' } else { $names_of[$to] })) { 'the indicator' }
    if ($script:has_icon -and -not (Test-Icon $icon $names_of[$to])) { 'the icon' }
    if ($now -notlike "*  $($names_of[$to])  *") { 'the command current' }
  )
  $right = $wrong.Count -eq 0
  Keep-Row ([ordered]@{
    cell = $script:cell; step = 'result'; program = $app.name; way = $way; from = (Other-Than $to); typed = $typed; right = $right; wrong = $wrong
    shown = $shown; shown_ms = @([Lab.Product]::SaidAt); icon = $icon; said = $said.text; now = $now
  })
  "$(if ($right) { 'right' } else { "WRONG: $($wrong -join ', ')" }): typed $typed; indicator '$($shown -join "', '")', $(if ($script:has_icon) { "icon '$icon', " })current '$now'"
}

# A tap in a window of the tool, for everything that is about the program and not about the programs typed into.
function Tap-Once($side, $what = 'tap') {
  $said = Try-Keys $script:elsewhere "$what, $side, 80"
  Need ($said -like 'right*') "a tap of $side Ctrl: $said"
}
# A tap of a key that is to do nothing now: exactly what the source from before gives, and its layout.
function Tap-In-Vain($side) {
  $said = Try-Keys $script:elsewhere "dead tap, $side, 80"
  Need ($said -like 'right*' -and [Lab.Native]::LayoutOf($script:elsewhere.top) -eq $layouts[(Other-Than $sides[$side][3])]) "it did something: $said"
}
function Press-Letters($count) {
  for ($n = 0; $n -lt $count; $n++) { Press 0x58 0x2d; Pause-For 40 }
}

# With the build whose own callback can be told to sleep, and which installs no hook anew for as long as it is told to. A key
# that Windows waits for takes as long as Windows waits, and one that the hook is not called for no time at all. Then the
# callbacks are quick again: a hook that sees nothing even now has been removed, and what the program does about that is its
# own doing from there on. The documentation does not say when Windows does it, so either end is a finding.
function Send-Letters($count, $every) {
  Stop-When-Broken
  $before = Keys-Seen
  [Lab.Product]::Play([double[]] @(0..(2 * $count - 1) | ForEach-Object { $_ * $every }), [int[]] @(0x58) * (2 * $count), [int[]] @(0x2d) * (2 * $count), [uint32[]] @(0, 2) * $count, $script:target[0], $script:target[1], $script:target[2])
  $took = [Lab.Product]::Took
  Pause-For 3000
  $seen = (Keys-Seen) - $before
  Record @{ cell = $script:cell; step = 'waits'; took = $took; seen = $seen }
  $waited = @($took | Where-Object { $_ -ge 50 } | Sort-Object)
  [pscustomobject]@{ seen = $seen; text = "of $(2 * $count) movements Windows waited for $($waited.Count)$(if ($waited) { ", $($waited[0]) to $($waited[-1]) ms each" }), and the hook saw $seen" }
}
# The callback for the press of Ctrl takes so long that Windows leaves the hook out when C goes down.
function Try-Late-Once {
  $script:folder = "$PWD\product\stall"
  try {
    $null = Start-Product
    $null = Bring $script:elsewhere 'before the hook is late'
    $said = Try-Left-Out { Need ((Ask-Program stall 1 700).code -eq 0) 'it cannot be told to sleep' }
    Tap-Once right
    Tap-Once left
    "$said; both keys switch"
  } finally {
    Get-Process winime -ErrorAction Ignore | Stop-Process -Force
    $script:folder = "$PWD\product"
  }
}
# Types until the program has found out that its hook is gone, and then both keys must switch.
function Wait-Again($again) {
  $since = [Diagnostics.Stopwatch]::StartNew()
  while ($since.ElapsedMilliseconds -lt 15000 -and (Count-Log 'is installed again') -eq $again) { Press-Letters 1; Pause-For 200 }
  $noticed = $since.ElapsedMilliseconds
  Need ((Count-Log 'is installed again') -gt $again) 'it was not installed again'
  $lines = @(Read-Log | Where-Object { $_ -like '*installed again*' -or $_ -like '*missed keys*' } | Select-Object -Last 2)
  Tap-Once right
  Tap-Once left
  "noticed $noticed ms later: $($lines -join '; '); both keys switch"
}
function Get-HookThread {
  $thread = @((Get-Process winime).Threads | Where-Object BasePriority -eq 15)
  Need ($thread.Count -eq 1) 'its thread was not found'
  $thread[0].Id
}
# Ctrl and C while the program is late: Windows waits for its hook, gives up and leaves it out, and what the program sees
# may look like Ctrl alone, whichever of the two is let go first. It must not switch. The letters come late enough to find it
# awake again.
function Try-Left-Out($first) {
  $waited = foreach ($what in 'Ctrl and C', 'Ctrl let go before C') {
    foreach ($side in 'right', 'left') {
      $said = Try-Keys $script:elsewhere "$what, $side, 800" $first
      $took = [Lab.Product]::Took[1]
      Need ($said -like 'right*') "$what, $side, of which C took $took ms: $said"
      Need ($took -ge 280) "Windows only waited $took ms for C, so the hook was not left out"
      Tap-Once $side
      $took
    }
  }
  "Windows waited $($waited -join ', ') ms for the press of C and went on without the hook; nothing was switched, and a whole tap of the same key right after it switches"
}
# As close to a removal as it can be made: the hook is gone, its thread is well, and the program has not been told. From the
# first key that is missed then, the program has two seconds to find out and to install the hook again. Nothing is switched
# until then, nothing is left of the keys it missed, and the first whole tap afterwards switches.
$missed_first = 'one letter', 'letters without a pause', 'a tap of right Ctrl', 'right Ctrl, held'
function Try-Taken($first) {
  $null = Bring $script:elsewhere 'before the hook goes'
  Tap-Once left
  $again, $before = (Count-Log 'is installed again'), (Keys-Seen)
  Need ((Ask-Program take-away).code -eq 0) 'the hook cannot be taken away'
  Need-Front $script:elsewhere 'the first key it misses'
  $down, $up = (0xa3, 0x1d, 1), (0xa3, 0x1d, 3)
  $began = [DateTime]::UtcNow
  $since = [Diagnostics.Stopwatch]::StartNew()
  try {
    switch ($first) {
      'a tap of right Ctrl' { Play ((0, $down), (60, $up)) }
      'right Ctrl, held' { Play (, (0, $down)) }
      default { Press-Letters 1 }
    }
    while ($since.ElapsedMilliseconds -lt 15000 -and (Count-Log 'is installed again') -eq $again) {
      if ($first -like 'letters*') { Press-Letters 1 } else { Pause-For 50 }
    }
    $line = Read-Log | Where-Object { $_ -like '*is installed again*' } | Select-Object -Last 1
    Pause-For 300
  } finally { if ($first -like '*held') { Play (, (0, $up)) $anywhere } }
  Need ((Count-Log 'is installed again') -eq $again + 1) "it was installed again $((Count-Log 'is installed again') - $again) times"
  $took = [Math]::Round(((Read-Time $line) - $began).TotalMilliseconds)
  Record @{ cell = $script:cell; step = 'missed'; first = $first; took = $took; line = $line }
  Need ($line -like '*Windows had removed it*') "it was there all the time: $line"
  Need ($took -le 2000) "it took $took ms"
  $typed = Type-Any $script:elsewhere
  Need ($typed -eq 'English' -and [Lab.Native]::LayoutOf($script:elsewhere.top) -eq $layouts.us) "something switched meanwhile: it types $typed"
  Tap-Once right
  "installed again $took ms after the first key it missed; nothing switched until then, and the next tap does"
}
# The time at the beginning of a line of the log.
function Read-Time($line) { [DateTime]::Parse(($line -split ' ')[0], [cultureinfo]::InvariantCulture, 'AdjustToUniversal, AssumeUniversal') }

# What changes the input sources of the person, in a Windows PowerShell that has everything ready and waits for a sign.
$changes = @{
  added = '$tips = ($list | Where-Object LanguageTag -like ''zh-Hans*'').InputMethodTips; $tips.Add(''' + $tips.wubi + ''')'
  removed = '$list.RemoveAt([array]::IndexOf(@($list.LanguageTag), ''zh-Hans-CN''))'}
$places = 'Control Panel\International\User Profile', 'Keyboard Layout\Preload', 'Software\Microsoft\CTF'
$sign = [Threading.EventWaitHandle]::new($false, 'AutoReset', 'cmdime-change')
function Start-Change($what) {
  Need ($script:is_owed -and -not $script:is_broken) 'the input sources are changed only inside With-Change'
  $null = $sign.Reset()
  $start = [Diagnostics.ProcessStartInfo]::new('powershell.exe')
  '-NoProfile', '-Command', ('$WarningPreference = ''SilentlyContinue''; $sign = [Threading.EventWaitHandle]::OpenExisting(''cmdime-change''); $list = Get-WinUserLanguageList; ' + $changes[$what] +
    '; ''ready''; if ($sign.WaitOne(60000)) { Set-WinUserLanguageList $list -Force; ''done'' }') | ForEach-Object { $start.ArgumentList.Add($_) }
  $start.RedirectStandardInput = $start.RedirectStandardOutput = $start.RedirectStandardError = $start.CreateNoWindow = $true
  $run = $script:changing = [Diagnostics.Process]::Start($start)
  $run.StandardInput.Close()
  $said = $run.StandardOutput.ReadLine()
  if ($said -ne 'ready') { throw "the change cannot be made ready: $said $($run.StandardError.ReadToEnd())" }
  $run
}
function End-Change($run) {
  $said = $run.StandardOutput.ReadToEnd() + $run.StandardError.ReadToEnd()
  $run.WaitForExit()
  if ($said.Trim() -ne 'done') { throw "the change was not made: $said" }
}
# Pinyin alone again, in its place.
function Put-Back {
  $said = powershell -NoProfile -Command ('$WarningPreference = ''SilentlyContinue''; $list = Get-WinUserLanguageList; if (@($list.LanguageTag) -notcontains ''zh-Hans-CN'') { $list.Insert(1, (New-WinUserLanguageList zh-Hans-CN)[0]) }; ' +
    '$tips = ($list | Where-Object LanguageTag -like ''zh-Hans*'').InputMethodTips; $tips.Clear(); $tips.Add(''' + $tips.pinyin + '''); Set-WinUserLanguageList $list -Force; ''done''')
  Need ("$said" -eq 'done') "the input sources could not be put back: $said"
}
# A change that did not come to its end is over before anything is put back. It could write its list once more after that.
function Stop-Change { if ($script:changing -and -not $script:changing.HasExited) { $script:changing.Kill(); $script:changing.WaitForExit() } }
# What has to be done whole. Somebody who stops the script in the middle of it stops it once, so it is done again then, from its
# beginning to its end, before anything else ends. What failed by itself is not done again, and nothing is once the mark is set.
function Do-Whole($work) {
  $is_over = $false
  try { & $work; $is_over = $true } catch { $is_over = $true; throw } finally { if (-not $is_over -and -not $script:is_broken) { $null = & $work } }
}
# For the end of a run, without a key: the list as it was. It is put back only where it is seen not to be so. Where that cannot
# be seen it is a failure, and nothing is written. Where every try had put it back and it is not so all the same, something else
# changed it, and that is a failure although it is as before now.
function See-As-Before($file) {
  $was_known, $is_same = $script:is_broken, $false
  try { $other = Compare-Sources $script:entered (Read-Sources $file); $is_same = -not $other } finally { if (-not $is_same) { $script:is_broken = $true } }
  if ($other) {
    Put-Back
    Pause-For 5000
    $still = Compare-Sources $script:entered (Read-Sources $file)
    Need (-not $still) ($still -join ' / ')
    Need $was_known "it was not as before when all was over, and is now: $($other -join ' / ')"
  }
  'the same as before'
}
$stopped = 'stopped before it was through'
function Stop-When-Broken { if ($script:is_broken) { throw 'nothing more is tried, because the input sources are not known to be as before' } }
# The one way in which the input sources of the person are changed, and the one way back. Set-Tips and Start-Change do nothing
# outside of it. That the way back is owed is set down before the work begins. However the work ends then, by itself, by an error
# or by somebody who stops the script, the same comes next: the list is put back and compared, and Pinyin has to type Chinese. The
# program is asked only after that, so nothing that it says, or does not say for long, can be in the way of it. What came of all
# that is a row of its own in any case.
#
# When it is not through, whatever ended it, it leaves a mark, and nothing takes that away again before the whole run is over: not a
# later look either that finds the list as it was, because something went wrong that nobody can name. With the mark no change is
# begun and nothing more is tried. No key goes out after it but those that the mode of Pinyin from the beginning needs at the very
# end, and the list is only put back.
#
# What is set in here can be seen by the work, so the names are such that it has none of them.
function With-Change($change_work, $change_tries = @('nothing'), $change_asks = $false) {
  Stop-When-Broken
  $change_row = [ordered]@{ cell = $script:cell; step = 'put back'; had_to_end = $null; sources = $null; other = $null; pinyin = $null; known_after = $null; why = $null }
  $change_over, $change_since = $false, [Diagnostics.Stopwatch]::new()
  $script:changing, $script:is_owed = $null, $true
  try { & $change_work } finally {
    try {
      Do-Whole { Go-Back $change_row $change_tries $change_since }
      if ($change_asks) {
        $change_known = Wait-Known $change_since
        $change_row.known_after = $change_known.took
        Need (-not $change_known.why) "$($change_known.why); Pinyin: $($change_row.pinyin)"
      }
      $script:put_back, $change_over = $change_row.sources, $true
    } catch { $change_row.why = "$_"; throw } finally {
      if (-not $change_over) {
        $script:is_broken = $true
        if (-not $change_row.why) { $change_row.why = $stopped }
      }
      $script:is_owed, $change_told = $false, $false
      # Somebody who stops the script while the row is written does not take it away.
      try { Record $change_row; $change_told = $true } finally { if (-not $change_told -and (Get-Content $journal -Tail 1) -notlike '*"step":"put back"*') { Record $change_row } }
    }
  }
}
# The list as it was, and Pinyin types Chinese. Often it does not by itself: taken out of the list and put back it gave nothing but
# letters in every window, each key late by five seconds, on three machines of three without the program (part unloaded-nothing of
# gaps.ps1), until its own process was ended. In 2 of 66 times not even then, nor after the end of ctfmon, but when it was taken
# out and put back once more. The trial of the program needs Pinyin afterwards, so all of that is done there when it is needed, and
# written down. In gaps.ps1 it is a finding that ends the run. What went wrong with the change that is made once more is the reason
# that is given afterwards, and then there is no further change.
$mending = 'nothing', 'ChsIME', 'ctfmon', 'the list, once', 'the list, twice', 'the list, three times'
function Go-Back($row, $tries, $since) {
  foreach ($try in $tries) {
    # Nothing of the look before, should this one end before its own.
    $row.had_to_end, $row.sources, $row.other, $row.pinyin, $why = $try, $null, $null, $null, $null
    Stop-Change
    if ($try -in 'ChsIME', 'ctfmon') { Get-Process $try -ErrorAction Ignore | Stop-Process -Force } else {
      if ($try -like 'the list*') {
        try { $again = Start-Change removed; $null = $sign.Set(); End-Change $again } catch { $why = "$_" } finally { Stop-Change }
        Pause-For 5000
      }
      Put-Back
      $since.Restart()
    }
    Pause-For 5000
    $row.sources = Read-Sources "$Out/put-back.json"
    $row.other = Compare-Sources $script:entered $row.sources
    # No key goes out where another list is in force.
    Need (-not $row.other) "the input sources are not as before: $($row.other -join ' / ')"
    $row.pinyin = try {
      $null = Bring $script:elsewhere "with Pinyin again; ended or done again before: $try"
      Begin-Chinese $script:elsewhere
      'types Chinese'
    } catch { "$_" }
    Need (-not $why) "$why; Pinyin: $($row.pinyin)"
    if ($row.pinyin -eq 'types Chinese') { return }
    if ($try -eq $tries[-1] -or $row.pinyin -notlike 'Pinyin typed English*') { See-Broken $script:elsewhere $row; throw $row.pinyin }
  }
}
# That the program knows that Pinyin is there again, and how long after the list was put back it was seen to: no sooner than Pinyin
# has typed. It has to call the source of right Ctrl by the name that Pinyin had at the start. When it does not get to know it,
# gives no answer or one that does not say so, that is handed back as a reason and not thrown.
function Wait-Known($since) {
  $asking = [Diagnostics.Stopwatch]::StartNew()
  for ($n = 0; $n -lt 100 -and $asking.ElapsedMilliseconds -lt 40000; $n++) {
    $said = try { Ask-Program status } catch { [pscustomobject]@{ code = $null; text = "$_" } }
    if ($said.code -eq 0 -and $names_of.pinyin -and @($said.text -split '\r?\n') -ccontains "right Ctrl: Chinese ($($names_of.pinyin))") { return [pscustomobject]@{ took = $since.ElapsedMilliseconds; why = $null } }
    Pause-For 200
  }
  [pscustomobject]@{ took = $null; why = "the program does not say that Pinyin is there again; it says: $(In-One-Line $said.text)" }
}
# What of the machine a key must not change.
function Read-Sources($file) { $it = Take-Snapshot $file; @($it.enabled) + $it.default }
function Compare-Sources($before, $after) { @(Compare-Object $before $after | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }) }

# What one tap of right Ctrl came to while the input sources changed. Either it switched to Pinyin, or it did nothing at all:
# the window kept its layout, nothing was shown, and the log of the program has the reason, which is that the key was off
# already when it was let go or that the layout was not loaded. That the two times are close to each other is no reason.
# $sent is when each key of this very tap went out: keys that are sent later leave other times behind. $asked is how often the
# program asked a window for a layout meanwhile, as it says itself: once when it switched, and else never.
function Judge-Tap($moment, $pressed, $sent, $typed, $has, $shown, $asked) {
  $released = [Math]::Round(($pressed - $moment).TotalMilliseconds + $sent[1])
  $lines = @(Read-Log | Where-Object { ($_ -like '*off: slot Chinese*' -or $_ -like '*taken its layout away*') -and (Read-Time $_) -gt $moment })
  $off = $lines | Where-Object { $_ -like '*off: slot Chinese*' } | Select-Object -First 1
  $noticed = if ($off) { [Math]::Round(((Read-Time $off) - $moment).TotalMilliseconds) }
  $knew = $null -ne $noticed -and $noticed -le $released
  $refused = @($lines | Where-Object { $_ -like '*taken its layout away*' }).Count -gt 0
  $stayed = $has -eq $layouts.us -and ($knew -or $refused) -and $shown.Count -eq 0 -and $asked -eq 0
  $right = if ($typed -ceq $types_as.pinyin) { -not $knew -and -not $refused -and $asked -eq 1 } else { $typed -ceq $types_as.us -and $stayed }
  # Some of the letters are gone, so they do not say whether it switched. The window, the log and the screen have to agree
  # all the same: nobody can tell only when they do.
  $is_short = $typed -cmatch '^n?i?h?a?o? ?$' -and $typed -cne $types_as.us
  $unclear = $is_short -and ($stayed -or ($has -eq $layouts.pinyin -and -not $knew -and -not $refused -and $asked -eq 1))
  [ordered]@{
    right = $right; unclear = $unclear; layout = '0x{0:x8}' -f $has; sent = $sent; released = $released; noticed = $noticed; knew = $knew; refused = $refused; asked = $asked
    shown = $shown; moment = $moment.ToString('o'); pressed = $pressed.ToString('o'); log = $lines
  }
}

# Right Ctrl is tapped so many milliseconds after the first sign that the input sources of the person changed, before the
# program can have a new list. Pinyin with another input method beside it: Pinyin is what it switches to. Pinyin gone: to
# nothing else, and it does not bring Pinyin back. Once the program knows, the key does nothing in either case. Neither does it
# in the tenth of a second in which Windows itself has unloaded every layout but the first and has not loaded that one again; the
# program says so in its log then. Those are counted apart.
$without_key = @{}
function Try-Changing($what, $delay) {
  $app = $script:elsewhere
  $is_tap = $null -ne $delay
  $moment, $pressed, $sent, $line, $final = $null, $null, $null, $null, $null
  [Lab.Product]::Sent = [double[]] @()
  With-Change {
    $change = Start-Change $what
    Begin-With $app us
    $before = Read-App $app
    if ($null -eq $before) { throw 'its text cannot be read' }
    $steps = Get-Script 'tap' right 80
    $asked = (See-Program).asked
    # There before a key goes out, and written down whatever ends the try: as in Try-Unloaded of gaps.ps1.
    $row = [ordered]@{
      cell = $script:cell; step = 'try'; program = $app.name; way = $(if ($is_tap) { "$what, right, $delay" } else { "$what, no key" }); from = 'us'; typed = $null; layout = $null; noticed = $null
      settled = $null; places = $null; sources = $null; shown = $null; sent = $null; moment = $null; pressed = $null; asked = $null
    }
    try {
      Need-Front $app 'the change'
      [Lab.Moments]::Begin($places)
      [Lab.Product]::BeginLook()
      try {
        $null = $sign.Set()
        Need ([Lab.Moments]::Any.WaitOne(15000)) 'nothing changed'
        $moment = Read-Time ([Lab.Moments]::Seen[0])
        if ($delay -gt 0) { Pause-For $delay }
        $pressed = [DateTime]::UtcNow
        if ($is_tap) { Play $steps }
        End-Change $change
        for ($n = 0; $n -lt 200 -and -not $line; $n++) {
          Pause-For 100
          $line = Read-Log | Where-Object { $_ -like '*off: slot Chinese*' -and (Read-Time $_) -gt $moment } | Select-Object -First 1
        }
        Need $line 'the program did not notice it'
        # The first line may only say that the layout is not loaded for the moment. This one is about the new list.
        $why = if ($what -eq 'added') { 'ambiguous' } else { 'is not enabled' }
        for ($n = 0; $n -lt 200 -and -not $final; $n++) {
          $final = Read-Log | Where-Object { $_ -like "*off: slot Chinese*$why*" -and (Read-Time $_) -gt $moment } | Select-Object -First 1
          if (-not $final) { Pause-For 100 }
        }
        Need $final 'the program did not get the new list'
        Pause-For 1500
      } catch { $row.why = "$_"; Pause-For 1500 } finally {
        $row.places, $row.shown = [Lab.Moments]::End(), @([Lab.Product]::EndLook())
        if ($moment) { $row.moment = $moment.ToString('o') }
        if ($pressed -and $is_tap) { $row.pressed = $pressed.ToString('o'); $row.sent = $sent = [Lab.Product]::Sent }
        if ($line) { $row.noticed = [Math]::Round(((Read-Time $line) - $moment).TotalMilliseconds) }
        if ($final) { $row.settled = [Math]::Round(((Read-Time $final) - $moment).TotalMilliseconds) }
      }
      $noticed, $settled, $shown = $row.noticed, $row.settled, $row.shown
      $row.sources = $sources = Read-Sources "$Out/$what.json"
      $row.layout = '0x{0:x8}' -f [Lab.Native]::LayoutOf($app.top)
      if ($is_tap) { $row.typed = $typed = Type-Keys $app @() $before { $args[0] -cin $types_as.us, $types_as.pinyin } }
      Need-Front $app 'after the change'
      $row.asked = $asked = (See-Program).asked - $asked
      if ($row.why) { throw $row.why }
      if ($is_tap) {
        $row.changed = $changed = Compare-Sources $without_key[$what] $sources
        foreach ($one in (Judge-Tap $moment $pressed $sent $typed ([Lab.Native]::LayoutOf($app.top)) $shown $asked).GetEnumerator()) { $row[$one.Key] = $one.Value }
        $row.right = $row.right -and -not $changed
        $row.step = 'result'
      } else {
        Need ($asked -eq 0) "nobody pressed anything, and the program asked for a layout $asked times"
        $row.step, $row.what, $row.line = 'without a key', $what, $line
      }
    } catch { if (-not $row.why) { $row.why = "$_" }; throw } finally {
      if ($row.step -eq 'try' -and -not $row.why) { $row.why = $stopped }
      if ($row.step -eq 'result') { Keep-Row $row } else { Record $row }
    }
    if (-not $is_tap) {
      Tap-In-Vain right
      # Now it is something to compare the others with.
      $without_key[$what] = $sources
      return "the program knew it after $noticed ms, and then the key does nothing: $($line -replace '^\S+ ')"
    }
    "$(if ($row.right) { 'right' } else { 'WRONG' }): '$typed' in $($row.layout), the tap ended after $($row.released) ms$(if ($row.refused) { ', when the layout was not loaded' }), the slot was off after $noticed ms and the new list was there after $settled ms; shown: '$($shown -join "', '")'$(if ($changed) { "; other sources than without the key: $($changed -join ' / ')" })"
  } $mending $true
}
function Try-Late($sleep, $every) {
  $script:folder = "$PWD\product\stall"
  try {
    $limit = (Get-ItemProperty 'HKCU:\Control Panel\Desktop').LowLevelHooksTimeout
    $null = Start-Product
    $null = Bring $script:elsewhere 'before the hook is late'
    Tap-Once left
    $again = Count-Log 'is installed again'
    try {
      Need ((Ask-Program stall 1000 $sleep).code -eq 0) 'it cannot be told to sleep'
      $asleep = Send-Letters 60 $every
      $null = Ask-Program stall 1000 0
      $awake = Send-Letters 5 0
    } finally { $null = Ask-Program stall 0 0 }
    Need ((Count-Log 'is installed again') -eq $again) 'it was installed again too early'
    $about = "limit in the registry: $(if ($null -eq $limit) { 'none' } else { "$limit ms" }); late: $($asleep.text); quick again: $($awake.text)"
    if ($awake.seen -gt 0) {
      Tap-Once right
      Tap-Once left
      return "Windows did not remove it. $about; both keys switch"
    }
    "Windows removed it. $about; $(Wait-Again $again)"
  } finally {
    Get-Process winime -ErrorAction Ignore | Stop-Process -Force
    $script:folder = "$PWD\product"
  }
}

# Another settings file for as long as something is tried.
function With-Settings($change, $try) {
  $kept = [IO.File]::ReadAllText($settings_file)
  try {
    $file = $kept | ConvertFrom-Json
    & $change $file
    [IO.File]::WriteAllText($settings_file, ($file | ConvertTo-Json -Depth 20))
    Pause-For 3000
    & $try
  } finally {
    [IO.File]::WriteAllText($settings_file, $kept)
    Pause-For 3000
  }
}

# A document of Notepad has the front while something is tried, where the acceptance list names it.
function In-Notepad($work) {
  $app = $script:document = Open-Any notepad
  try { First-Key $app; & $work $app } finally { if ($script:document) { Close-Any $script:document; $script:document = $null } }
}

$refused = [ordered]@{
  'right Shift' = @{ kind = 'oneShotModifier'; gesture = 'tap'; keyCode = 60; keyName = 'right-shift'; modifiers = @() }
  'left Win' = @{ kind = 'oneShotModifier'; gesture = 'tap'; keyCode = 55; keyName = 'left-command'; modifiers = @() }
  'control+space' = @{ kind = 'keyPress'; keyCode = 49; keyName = 'space'; modifiers = @('control') }
}
function Try-Refused($key) {
  With-Settings { param($file) $file.bindings[0].trigger = [pscustomobject] $refused[$key] } {
    $line = (Ask-Program status).text -split '\r?\n' | Where-Object { $_ -like "*binding 1 ($key)*" }
    Need $line 'it says nothing of it'
    Tap-Once right
    Tap-In-Vain left
    if ($script:has_icon) {
      $icon = Read-Icon
      # The tap in vain left it in Pinyin.
      Need ((Test-Icon ($icon -split '\r?\n')[0] $names_of.pinyin) -and $icon -match '\n') "the icon does not say that something is off: $icon"
    }
    "$line; the other key works"
  }
}

# A window behind is in Pinyin and types English there. The one in front is switched to and fro by its keys alone.
function Try-Behind($last) {
  $behind = $script:elsewhere
  $app = $script:document = Open-Any notepad
  try {
    First-Key $app
    $null = Bring $behind 'to prepare it'
    Begin-Chinese $behind
    for ($n = 0; (Type-Into $behind) -ne 'English'; $n++) {
      if ($n -eq 2) { throw 'Shift did not make Pinyin type English' }
      Need-Front $behind 'Shift'
      Press 0xa0 0x2a
      $null = Rest $behind 'after Shift'
    }
    $null = Bring $app 'in front of it'
    $order = if ($last -eq 'us') { 'right', 'left' } else { 'left', 'right' }
    for ($n = 0; $n -lt 10; $n++) {
      foreach ($side in $order) {
        Need-Front $app 'a tap'
        Play (Get-Script tap $side -1)
        for ($wait = 0; $wait -lt 40 -and [Lab.Native]::LayoutOf($app.top) -ne $layouts[$sides[$side][3]]; $wait++) { Pause-For 50 }
        Need ($wait -lt 40) "tap $n of $side Ctrl did not switch"
        Pause-For 200
      }
    }
    $front = Type-Any $app
    Need ($front -eq $language_of[$last]) "the window in front types $front after the last tap"
    $came = Bring $behind 'again'
    $typed = Type-Any $behind
    $layout = [Lab.Native]::LayoutOf($behind.top)
    # As shipped, Windows has one layout for all windows, and that is the one of the last tap.
    Need ($typed -eq 'English' -and $layout -eq $layouts[$last]) ("it types $typed, with the layout 0x{0:x8}" -f $layout)
    # Pinyin as it was found: Shift once more, when it is active here.
    $null = Send-To $behind pinyin
    if ((Type-Any $behind) -ne 'Chinese') { Press 0xa0 0x2a; $null = Rest $behind 'after Shift again'; $null = Type-Into $behind }
    $mode = Type-Any $behind
    Need ($mode -eq 'Chinese') "Pinyin types $mode there now, and typed Chinese before"
    "20 taps in front, which types $front; the window behind has $($came.layout) and types English"
  } finally {
    if ($script:document) { Close-Any $script:document; $script:document = $null }
  }
}

# The indicator is to be seen for more than a second. What it says has to be so all that time.
function Try-Follow($what) {
  $app = $script:document = Open-Any notepad
  try {
    Begin-With $app pinyin
    Play (Get-Script tap left -1)
    for ($n = 0; $n -lt 50 -and [Lab.Product]::Indicator() -cne $names_of.us; $n++) { Pause-For 10 }
    Need ($n -lt 50) 'the indicator did not come'
    $wanted = if ($what -eq 'another layout') {
      $null = [Lab.Native]::PostMessageW($app.top, 0x50, 0, $layouts.pinyin)
      $names_of.pinyin
    } else {
      [Lab.Native]::mouse_event(1, 0, 0, 0, 0)
      $null = [Lab.Native]::SetForegroundWindow($script:elsewhere.top)
      if ($what -like '*and back') { $null = [Lab.Native]::SetForegroundWindow($app.top) }
      ''
    }
    [Lab.Product]::WatchIndicator(600)
    $said, $at = @([Lab.Product]::Said), @([Lab.Product]::SaidAt)
    $front = if ($what -eq 'another window') { $script:elsewhere.top } else { $app.top }
    Need ([Lab.Native]::GetForegroundWindow() -eq $front) 'the wrong window was in front at the end'
    $seen = @(for ($n = 0; $n -lt $said.Count; $n++) { "$($at[$n]) ms: '$($said[$n])'" }) -join ', '
    Need ("$($said | Select-Object -Last 1)" -ceq $wanted -and ($said.Count -eq 0 -or $at[-1] -le 400)) "it said: $seen"
    "it said: $seen"
  } finally {
    if ($script:document) { Close-Any $script:document; $script:document = $null }
  }
}

# A window that takes its time to change its layout, or never does. For csc.exe of Windows, so in C# 5.
$slow_source = @'
using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Forms;

class Slow : IMessageFilter {
  [DllImport("user32.dll")] static extern IntPtr DefWindowProcW(IntPtr window, uint message, IntPtr what, IntPtr value);
  static int delay, count;
  static string mark;
  static Form form;

  public bool PreFilterMessage(ref Message message) {
    if (message.Msg != 0x50) return false;
    form.Text = mark + " asked " + ++count + " for 0x" + (message.LParam.ToInt64() & 0xffffffff).ToString("x8");
    if (delay == 0) return true;
    var late = message;
    var timer = new Timer { Interval = delay };
    timer.Tick += delegate { timer.Stop(); DefWindowProcW(late.HWnd, 0x50, late.WParam, late.LParam); };
    timer.Start();
    return true;
  }

  [STAThread]
  static void Main(string[] words) {
    mark = words[0];
    delay = int.Parse(words[1]);
    Application.AddMessageFilter(new Slow());
    form = new Form { Text = mark, Width = 500, Height = 300, StartPosition = FormStartPosition.CenterScreen };
    form.Controls.Add(new TextBox { Dock = DockStyle.Fill, Multiline = true });
    Application.Run(form);
  }
}
'@
function Build-Slow {
  $folder = [IO.Path]::GetDirectoryName($script:program)
  Set-Content "$folder\slow.cs" $slow_source -Encoding utf8
  $said = & "$env:windir\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe /platform:x64 "/out:$folder\slow.exe" "$folder\slow.cs"
  if ($LASTEXITCODE -ne 0) { throw "csc.exe: $said" }
  "$folder\slow.exe"
}

# What the indicator says after a tap, held against the layout the window really had meanwhile. Zero is a window that never
# changes. In every case the window has to say in its title that it was asked once, and for the layout of that key. What it
# does then can take it longer than it was told, and only for this it gets three tries. It can be left for another one
# meanwhile, and that one can be left for it again; it changes all the same.
function Try-Slow($delay, $then = 'stays', $beside = $null) {
  for ($try = 1; $try -le 3; $try++) {
    $did, $said = Try-Slow-Once $delay $then $beside
    if ($did) { return $said }
    Pause-For 2000
  }
  throw "the window did not do what it was started for: $said"
}
function Try-Slow-Once($delay, $then, $beside) {
  $script:opened++
  $mark = "cmdime-slow-$delay-$script:opened"
  $number, $went = (Start-Medium (Build-Slow) "$mark $delay"), $null
  try {
    for ($n = 0; $n -lt 40 -and ($top = [Lab.Native]::Find($mark)) -eq [IntPtr]::Zero; $n++) { Pause-For 250 }
    # Its field is read like that of Notepad.
    $app = [pscustomobject]@{ name = 'notepad'; top = $top; mark = $mark }
    $null = Bring $app 'the slow window'
    $typed = Type-Any $app
    $had = $language_of.Keys | Where-Object { $language_of[$_] -eq $typed }
    Need $had "it typed $typed to begin with"
    $to = Other-Than $had
    Need-Front $app 'the tap'
    Need ([Lab.Native]::TitleOf($top) -ceq $mark) 'it was asked before the tap'
    Play (Get-Script tap $(if ($to -eq 'us') { 'left' } else { 'right' }) -1)
    if ($then -ne 'stays') {
      Pause-For 200
      $null = [Lab.Native]::SetForegroundWindow($beside.top)
      if ($then -eq 'comes back') {
        Pause-For 200
        $went = [Lab.Native]::GetForegroundWindow() -eq $beside.top
        Need $went 'the other window did not come to the front'
        $null = [Lab.Native]::SetForegroundWindow($top)
      }
    }
    [Lab.Product]::WatchIndicator(5000, $top)
    $said, $at, $changed = @([Lab.Product]::Said), @([Lab.Product]::SaidAt), [Lab.Product]::ChangedAt
    $front = if ($then -eq 'is left') { $beside.top } else { $top }
    Need ([Lab.Native]::GetForegroundWindow() -eq $front) 'the wrong window was in front at the end'
    $title = [Lab.Native]::TitleOf($top)
    Record ([ordered]@{ cell = $script:cell; step = 'indicator'; delay = $delay; then = $then; beside = $beside.name; went = $went; had = $had; to = $to; title = $title; names = $names_of; said = $said; at = $at; changed = $changed })
    Need ($title -ceq "$mark asked 1 for 0x$('{0:x8}' -f $layouts[$to])") "one tap has to ask it once, for the layout of $to, and its title is '$title'"
    $seen = "had $had, $(if ($changed -lt 0) { 'which stayed' } else { "another one after $changed ms" }); the indicator said: $(@(for ($n = 0; $n -lt $said.Count; $n++) { "$($at[$n]) ms: '$($said[$n])'" }) -join ', ')"
    Need (Test-Said $names_of[$had] $names_of[$to] $changed ($then -ne 'stays') $said $at) $seen
    if ($script:has_icon) {
      $there = $layouts.Keys | Where-Object { $layouts[$_] -eq [Lab.Native]::LayoutOf($front) }
      $icon = Read-Icon
      Need (Test-Icon $icon $names_of[$there]) "the window in front has $there, and the icon says $icon"
      $seen += "; icon '$icon'"
    }
    $did = if ($delay -eq 0) { $changed -lt 0 } elseif ($delay -lt 2000) { $changed -gt 500 -and $changed -lt 1900 } else { $changed -gt 2100 }
    if ($did -and $then -ne 'is left') {
      $typed = Type-Any $app
      $wanted = $language_of[$(if ($delay -eq 0) { $had } else { $to })]
      Need ($typed -eq $wanted) "it types $typed at the end; $seen"
      $seen += "; it types $typed at the end"
    }
    $did, $seen
  } finally {
    Get-Process -Id $number -ErrorAction Ignore | Stop-Process -Force
  }
}
# Before two seconds nothing is said but the new source, as soon as it is there. Then the old one is said when it still is
# there, and the new one as soon as it comes. A window that was left is not spoken of.
function Test-Said($old, $new, $changed, $leaves, $said, $at) {
  $words = @(for ($n = 0; $n -lt $said.Count; $n++) { if ($said[$n] -cne '') { , ($said[$n], $at[$n]) } })
  $wanted = @(
    if (-not $leaves) {
      if ($changed -lt 0 -or $changed -gt 2000) { , ($old, 2000) }
      if ($changed -ge 0) { , ($new, $changed) }
    }
  )
  if ($words.Count -ne $wanted.Count) { return $false }
  for ($n = 0; $n -lt $words.Count; $n++) {
    if ($words[$n][0] -cne $wanted[$n][0] -or $words[$n][1] -lt $wanted[$n][1] - 100 -or $words[$n][1] -gt $wanted[$n][1] + 400) { return $false }
  }
  $true
}

function Test-Icons {
  $null = Bring $script:elsewhere 'the icon'
  $icons = foreach ($source in 'us', 'pinyin') { $null = Send-To $script:elsewhere $source; Pause-For 600; Read-Icon }
  Need ((Test-Icon $icons[0] $names_of.us) -and (Test-Icon $icons[1] $names_of.pinyin)) "the icon is called $($icons -join ', ')"
  "the icon still follows: $($icons -join ', ')"
}
# The taskbar starts anew, as after a crash. That closes windows of the shell, so it is done on the cloud desktop alone.
function Try-New-Taskbar {
  $before = [Lab.Product]::Taskbar()
  Get-Process explorer | Stop-Process -Force
  for ($n = 0; $n -lt 80 -and ($now = [Lab.Product]::Taskbar()) -in [IntPtr]::Zero, $before; $n++) {
    if ($n -eq 40) { Start-Process explorer }
    Pause-For 250
  }
  Need ($now -notin [IntPtr]::Zero, $before) 'there is no new taskbar'
  Pause-For 5000
  Test-Icons
}

$tap_ways = foreach ($gap in 0, 10, 30, 80) { "tap, right, $gap"; "tap, left, $gap" }
$once_ways = @('again, right, 80', 'again, left, 80', 'letter let go, right, 300', 'letter let go, left, 300') +
  @(foreach ($side in 'right', 'left') { 'Ctrl and C', 'Ctrl let go before C', 'wheel', 'held' | ForEach-Object { "$_, $side, 80" } })
# In a document of their own: a click has to be beside the text, and a line that has grown long would get under it.
$click_ways = foreach ($side in 'right', 'left') { "click, $side, 80"; "fast click, $side, 80" }
$look_ways = 'look: tap to pinyin', 'look: tap to us', 'look: command to pinyin', 'look: command to us', 'watch: Win and Space to pinyin', 'watch: Win and Space to us'

# What the program says of the two input methods with one layout, without a key and without another window in front.
function Wait-Ambiguous($wanted) {
  $since = [Diagnostics.Stopwatch]::StartNew()
  do {
    Pause-For 100
    $why = (Ask-Program status).text -split '\r?\n' | Where-Object { $_ -like '*ambiguous*' }
  } while ([bool] $why -ne $wanted -and $since.ElapsedMilliseconds -lt 20000)
  Need ([bool] $why -eq $wanted) "it did not notice within 20 s$(if ($why) { ": $why" })"
  $since.ElapsedMilliseconds, $why
}
# Callers that say nothing take every place there is. Whoever has something to say gets one before long, and the keys do not
# notice.
function Try-Silent {
  $callers = @()
  try {
    for ($n = 0; $n -lt 16; $n++) {
      $caller = [IO.Pipes.NamedPipeClientStream]::new('.', "WinIME-$((Get-Process -Id $PID).SessionId)", 'InOut')
      $callers += $caller
      $caller.Connect(2000)
    }
    $since = [Diagnostics.Stopwatch]::StartNew()
    $said = Ask-Program status
    $took = $since.ElapsedMilliseconds
    Need ($said.code -eq 0 -and $took -lt 9000) "after $took ms it said: $(In-One-Line $said.text)"
    Tap-Once right
    Tap-Once left
    "answered after $took ms, and both keys switch"
  } finally { $callers | ForEach-Object Dispose }
}
# Ctrl goes down before the program is there and comes up in its presence. Windows repeats a key that is held.
function Try-Held-At-Start {
  $null = Bring $script:elsewhere 'before the program starts'
  Begin-With $script:elsewhere us
  $before = Read-App $script:elsewhere
  $down, $up = (0xa3, 0x1d, 1), (0xa3, 0x1d, 3)
  Play (, (0, $down))
  try { $number = Start-Product; Need-Front $script:elsewhere 'the release'; Play (, (0, $down)) } finally { Play (, (60, $up)) $anywhere }
  Pause-For 500
  $typed = Type-Into $script:elsewhere $before $false $true
  Need ($typed -eq 'English') "it types $typed"
  "process $number; right Ctrl was held before, and its release switches nothing"
}
# What there is before anything is changed: the input sources and the one that is selected. All of it has to be something that
# can be put back, and a winime that is there already is not ended. If not, nothing is opened, switched or changed.
function Keep-Entry {
  $lost = $script:failed
  Measure-It 'what there is before anything is changed' {
    $it = $script:snapshot = Take-Snapshot "$Out/before.json"
    $script:entered, $script:entry_mode = (@($it.enabled) + $it.default), $null
    Need (-not $it.processes) "winime is there already, process $($it.processes -join ', ')"
    $script:entry = $layouts.Keys | Where-Object { ('0x{0:x8}' -f $layouts[$_]) -eq $it.current }
    Need $script:entry "the window in front has $(if ($it.current) { "the layout $($it.current), which is none of those that can be selected here" } else { 'no layout that can be read' })"
    # Put-Back makes this list and no other one.
    $methods = @($it.enabled | Where-Object { $_ -like 'zh-Hans*, 0804:*' })
    Need ($methods.Count -eq 1 -and $methods[0] -like "zh-Hans-CN, $($tips.pinyin) = *" -and ($it.enabled -match '^Languages = \S+ zh-Hans-CN( |$)')) "Chinese is not the second language with Pinyin alone: $($methods -join ' / ')"
    "$script:entry is selected, Pinyin is the only Chinese input method, and no winime is running"
  }
  if ($script:failed -ne $lost) { throw 'nothing is tried, because it could not be put back' }
}
# Without the mode there is no way back to it, so nothing else is tried then.
function Begin-Entry {
  $lost = $script:failed
  Measure-It 'the mode of Pinyin before' { See-Mode }
  if ($script:failed -ne $lost) { throw 'nothing is tried, because the mode of Pinyin is not known' }
}
# In which mode Pinyin is in the window of the tool, before anything else is done with it.
function See-Mode {
  $null = Bring $script:elsewhere 'the mode of Pinyin'
  if ([Lab.Native]::LayoutOf($script:elsewhere.top) -ne $layouts.pinyin) { $null = Send-To $script:elsewhere pinyin }
  $mode = Type-Any $script:elsewhere
  Need ($mode -in 'Chinese', 'English') "Pinyin typed $mode"
  $script:entry_mode = $mode
  Begin-Chinese $script:elsewhere
  $null = Send-To $script:elsewhere $script:entry
  "Pinyin types $script:entry_mode, and $script:entry is selected"
}
# Both as they were. The source also when the mode cannot be had again.
function Restore-Entry {
  $mode = 'the mode of Pinyin was not known'
  try {
    $null = Bring $script:elsewhere 'the source and the mode from the beginning'
    if ($script:entry_mode) { $null = Enter-Mode $script:elsewhere $script:entry_mode; $mode = "Pinyin types $script:entry_mode" }
  } finally {
    $null = Bring $script:elsewhere 'the source from the beginning'
    if ([Lab.Native]::LayoutOf($script:elsewhere.top) -ne $layouts[$script:entry]) { $null = Send-To $script:elsewhere $script:entry }
  }
  "$mode, and $script:entry is selected"
}

# ---- the four programs, each opened and closed once before anything is tried

# Programs of these four kinds that have a window, by name and number. What they show is not looked at.
function Get-Others { @(Get-Process notepad, msedge, Code, WindowsTerminal -ErrorAction Ignore | Where-Object MainWindowHandle -ne ([IntPtr]::Zero) | ForEach-Object { "$($_.ProcessName) $($_.Id)" } | Sort-Object) }
# What was started for one test document has its mark among its words. Nobody else is asked for theirs.
function Get-Marked($mark) { @(Get-CimInstance Win32_Process -Filter "CommandLine LIKE '%$mark%'" | Select-Object @{ n = 'id'; e = { [int] $_.ProcessId } }, @{ n = 'name'; e = { $_.Name } }) }
# What is not as it was before anything was opened.
function Find-Changes($now, $others) {
  foreach ($key in $now.Keys) {
    $old, $new = ($script:snapshot[$key] -join '; '), ($now[$key] -join '; ')
    if ($old -cne $new) { "$key was '$old' and is '$new'" }
  }
  $is = Get-Others
  if (($others -join ', ') -cne ($is -join ', ')) { "the programs that were there were '$($others -join ', ')' and are '$($is -join ', ')'" }
}

# The window has to belong to a program that was started for it, and its document has to stay empty for a second. Gives the
# number of characters, and never what they are.
function Test-Opened($app, $mark, $folder, $began) {
  Need ($app.mark -ceq $mark -and $app.folder -eq $folder) 'it is not the document that was to be opened'
  Need ([Diagnostics.Process]::GetProcessById($app.process).StartTime -ge $began) 'its window belongs to a program that was there before'
  $length, $same = $null, 0
  for ($n = 0; $n -lt 40 -and $same -lt 4; $n++) {
    $text = Read-App $app
    # The title alone does not say that the program behind the field runs.
    $is_there = $app.name -ne 'terminal' -or (Split-Path $Lab -Leaf) -in (Get-Marked $mark).name
    $length = if ($null -ne $text) { $text.Length }
    $same = if ($length -eq 0 -and $is_there -and [Lab.Native]::TitleOf($app.top).Contains($mark)) { $same + 1 } else { 0 }
    Pause-For 250
  }
  Need ($same -ge 4) $(if ($null -eq $length) { 'its text cannot be read' } elseif ($length) { "it is not empty but has $length characters" } else { 'it does not show the test document' })
  $length
}
# Ends what was started for the document and nothing else, and says what is still there after ten seconds.
function Remove-Opened($app, $mark, $folder, $began) {
  if ($app) { Stop-Tree $app.process $began }
  for ($n = $gone = 0; $n -lt 40 -and $gone -lt 4; $n++) {
    $marked = Get-Marked $mark
    $marked | ForEach-Object { Stop-Tree $_.id $began }
    if (-not $marked) { Remove-Item $folder -Recurse -Force -ErrorAction Ignore }
    $left = @(
      if ([Lab.Native]::Find($mark) -ne [IntPtr]::Zero) { 'its window' }
      $marked | ForEach-Object { "$($_.name) $($_.id)" }
      if (Test-Path $folder) { 'its folder' }
    )
    $gone = if ($left) { 0 } else { $gone + 1 }
    Pause-For 250
  }
  Need ($gone -ge 4) "still there: $($left -join ', ')"
}
function Prepare-Program($name) {
  $mark, $others = "cmdime-a-w$PID-$script:opened-", (Get-Others)
  $folder = "$([IO.Path]::GetTempPath().TrimEnd('\'))\cmdime-apps\$mark"
  $began, $app, $length, $opened_ms = [DateTime]::Now, $null, $null, $null
  $wrong = [Collections.Generic.List[string]]::new()
  try {
    $app = Open-App $name
    $opened_ms = [Math]::Round(([DateTime]::Now - $began).TotalMilliseconds)
    $length = Test-Opened $app $mark $folder $began
  } catch { $wrong.Add("$_") } finally {
    try { Remove-Opened $app $mark $folder $began } catch { $wrong.Add("$_") }
    for ($n = 0; $n -lt 40 -and (Get-FrontLayout) -ne $script:snapshot.current; $n++) { Pause-For 250 }
    try { Find-Changes (Take-Snapshot "$Out/prepare-$name.json") $others | ForEach-Object { $wrong.Add($_) } } catch { $wrong.Add("$_") }
    Record @{ cell = $script:cell; step = 'prepared'; program = $name; mark = $mark; opened_ms = $opened_ms; characters = $length; others = $others; wrong = @($wrong) }
  }
  if ($wrong) { throw ($wrong -join ' / ') }
  "opened after $opened_ms ms, empty, and closed again; everything is as it was"
}
# The first start of a program on a new machine can take longer than a document is waited for. It is had here, once for each,
# with nothing pressed, selected or brought to the front. That is no try and says nothing about first starts: it stands in a file
# of its own, and a program that does not open, is not empty or does not go away ends everything, without another start.
function Measure-Preparation {
  $journal, $lost = "$Out/prepare.jsonl", $script:failed
  foreach ($name in 'notepad', 'chromium', 'vscode', 'terminal') {
    Measure-It "prepare $name" { Prepare-Program $name }
    if ($script:failed -ne $lost) { throw "nothing is tried, because $name could not be prepared" }
  }
}

function Measure-Product {
  $script:folder = "$PWD\product"
  $script:caller, $script:program, $script:rows, $script:document, $script:is_owed, $script:is_broken = $null, '', @(), $null, $false, $false
  $hosts = 'lab', 'notepad', 'chromium', 'vscode', 'terminal'
  $seldom = if ($Rounds -ge 5) { 3 } else { 1 }
  Measure-It 'the programs' { Save-Versions "$Out/versions.json" }
  Measure-It 'the program that opens the others' { $script:program = Build-Caller; 'built' }
  Keep-Entry
  Measure-Preparation
  Open-Other
  try {
    Begin-Entry
    # Without the program the same keys change nothing.
    foreach ($side in 'right', 'left') {
      Measure-It "without the program, $side" {
        $count = [Math]::Max(3, $Rounds)
        for ($n = 1; $n -le $count; $n++) { Tap-In-Vain $side }
        "$count of $count stay as they were"
      }
    }
    Measure-It 'the program starts' {
      $number = Start-Product
      $first = Read-Log | Where-Object { $_ -like '*input source*' -or $_ -like '*off:*' }
      "process $number; $($first -join '; ')"
    }
    foreach ($words in 'list', 'current', 'status') { Measure-It "winimectl $words" { $said = Ask-Program $words; Need ($said.code -eq 0) "exit $($said.code): $(In-One-Line $said.text)"; "exit $($said.code): $(In-One-Line $said.text)" } }
    Measure-It 'the names of the two' {
      foreach ($source in 'us', 'pinyin') {
        $line = (Ask-Program list).text -split '\r?\n' | Where-Object { $_ -like "*slot $($slots[$source])*" }
        $names_of[$source] = ($line -split '  ')[1]
        Need $names_of[$source] "no line of the list has the slot $($slots[$source])"
      }
      $names_of.us, $names_of.pinyin -join ', '
    }
    Measure-It 'its rights, and those of the taskbar' {
      $own, $bar = [Lab.Product]::LevelOf((Get-Process winime).Id), [Lab.Product]::LevelOf((Get-Process explorer | Select-Object -First 1).Id)
      Need ($own -eq 0x2000) ('it runs at level 0x{0:x}' -f $own)
      $script:has_icon = $bar -le $own
      'it runs at level 0x{0:x}, the taskbar at 0x{1:x}: {2}' -f $own, $bar, $(if ($script:has_icon) { 'its icon is looked at' } else { 'no icon for now' })
    }
    if ($script:has_icon) { Measure-Icon }
    Measure-It 'the settings of a first run' { Need (Test-Path $settings_file) 'there is no file'; (Get-Content $settings_file -Raw | ConvertFrom-Json).bindings.trigger.keyName -join ', ' }
    foreach ($name in $hosts) {
      Measure-Ways $name $tap_ways $Rounds ${function:Try-Keys}
      Measure-Ways $name $once_ways $seldom ${function:Try-Keys}
      Measure-Ways $name $click_ways $seldom ${function:Try-Keys}
      Measure-Ways $name $look_ways 1 ${function:Try-Look}
    }
    $null = Bring $script:elsewhere 'after the documents'
    foreach ($last in 'us', 'pinyin') { Measure-It "a window behind, the last tap to $last" { Try-Behind $last } }
    foreach ($what in 'another layout', 'another window', 'another window and back') { Measure-It "the indicator while it is seen, $what" { Try-Follow $what } }
    $null = Bring $script:elsewhere 'after that'

    Measure-It 'winimectl list, Notepad in front' {
      In-Notepad {
        param($app)
        Need-Front $app 'the list'
        $said = Ask-Program list
        Need-Front $app 'after the list'
        Need ($said.code -eq 0) "exit $($said.code): $(In-One-Line $said.text)"
        foreach ($source in 'us', 'pinyin') { Need (@($said.text -split '\r?\n' | Where-Object { $_ -clike "0x*  $($names_of[$source])  *  slot $($slots[$source])" }).Count -eq 1) "not one line for ${source}: $(In-One-Line $said.text)" }
        In-One-Line $said.text
      }
    }
    Measure-It 'exchanged keys in the settings file' {
      In-Notepad {
        param($app)
        With-Settings { param($file) $file.bindings[0].trigger, $file.bindings[1].trigger = $file.bindings[1].trigger, $file.bindings[0].trigger } {
          $kept = $sides.left[3], $sides.right[3]
          $sides.left[3], $sides.right[3] = $sides.right[3], $sides.left[3]
          try {
            foreach ($side in 'left', 'right') { $said = Try-Keys $app "tap, $side, 80"; Need ($said -like 'right*') "a tap of $side Ctrl: $said" }
          } finally { $sides.left[3], $sides.right[3] = $kept }
        }
      }
      'each does what the other one did'
    }
    foreach ($key in $refused.Keys) { Measure-It "a key it does not take: $key" { Try-Refused $key } }
    foreach ($delay in 1000, 3000, 0) { Measure-It "a window that changes after $delay ms" { Try-Slow $delay } }
    foreach ($then in 'is left', 'comes back') { Measure-It "a window that changes after 1000 ms and $then" { In-Notepad { param($app) Try-Slow 1000 $then $app } } }
    $null = Bring $script:elsewhere 'after the slow windows'
    Measure-It 'a window with more rights in front' {
      $again = Count-Log 'missed keys for a second'
      # This script has them, and whatever it starts. The document is one of its own like all the others.
      $mark = "cmdime-above-$PID"
      $folder = "$([IO.Path]::GetTempPath().TrimEnd('\'))\cmdime-apps\$mark"
      $null = New-Item -ItemType Directory -Force $folder
      [IO.File]::WriteAllText("$folder\$mark.txt", '')
      $above = Start-Process "$env:windir\System32\notepad.exe" (Word "$folder\$mark.txt") -PassThru
      $down, $up = (0xa2, 0x1d, 0), (0xa2, 0x1d, 2)
      try {
        for ($n = 0; $n -lt 40 -and ($top = [Lab.Native]::Find($mark)) -eq [IntPtr]::Zero; $n++) { Pause-For 250 }
        Need ($top -ne [IntPtr]::Zero -and [Lab.Native]::ProcessOf($top) -eq $above.Id) 'its window did not come'
        Need ([Lab.Product]::LevelOf($above.Id) -eq 0x3000) 'it does not have more rights'
        $null = Bring $script:elsewhere 'before it'
        # Pressed here and let go there, where the hook does not see it.
        Begin-With $script:elsewhere us
        Play (, (0, $down))
        Pause-For 200
        [Lab.Native]::mouse_event(1, 0, 0, 0, 0)
        $null = [Lab.Native]::SetForegroundWindow($top)
        Pause-For 1000
        $looks = @((See-Program).looks)
        Play (, (0, $up)) $anywhere
        Need-Front ([pscustomobject]@{ name = 'notepad'; top = $top; mark = $mark }) 'above'
        Press-Letters 60
        Pause-For 2000
        # For the program Ctrl never came up, and still it has to stop looking for keys that another program keeps.
        $looks += (See-Program).looks
        Record @{ cell = $script:cell; step = 'looks'; looks = $looks }
        Need ($looks[0] -eq $looks[1]) "it still looks although nobody holds Ctrl: $looks"
      } finally { Play (, (0, $up)) $anywhere; $above.Kill(); $above.WaitForExit(5000) | Out-Null; Remove-Item $folder -Recurse -Force -ErrorAction Ignore }
      $null = Bring $script:elsewhere 'after it'
      Tap-Once right
      Need ((Count-Log 'missed keys for a second') -eq $again) 'the hook was installed again for keys that it is not to see'
      'the hook was not installed again for it, and nobody looked for kept keys; a tap afterwards switches'
    }
    Measure-It 'a thousand keys and the time they took' {
      Tap-Once left
      Press-Letters 520
      $times = (Ask-Program times).text -split '\r?\n' | ForEach-Object { , [long[]] ($_ -split ' ') }
      $times | ForEach-Object { "$_" } | Set-Content "$Out/times.txt" -Encoding utf8
      Need ($times.Count -eq 1000 -and $times[-1][0] - $times[0][0] -eq 999) "there are $($times.Count) of them"
      $sorted = @($times | ForEach-Object { $_[1] } | Sort-Object)
      Need ($sorted[-1] -lt 50000 -and $sorted[989] -lt 5000) "the longest took $($sorted[-1]) us, 99% of them at most $($sorted[989]) us"
      "the longest took $($sorted[-1]) us, 99% of them at most $($sorted[989]) us"
    }
    Measure-It 'nobody touches anything for ten seconds' {
      $process = Get-Process winime
      $began = $process.TotalProcessorTime
      Pause-For 10000
      $process.Refresh()
      "only measured: $([Math]::Round(($process.TotalProcessorTime - $began).TotalMilliseconds)) ms of processor time, $([Math]::Round($process.PrivateMemorySize64 / 1MB, 1)) MB, $($process.HandleCount) handles"
    }
    Measure-It 'the watch over the hook was quiet' {
      $said = Count-Log 'missed keys for a second'
      Need ($said -eq 0) "it said $said times that the hook missed keys"
      'not a single time'
    }
    Measure-It 'the program ends' { Stop-Product }
    Measure-It 'the source and the mode from the beginning' { Restore-Entry }
    Close-Other
    Measure-It 'nothing is left behind' {
      Pause-For 3000
      $now = Take-Snapshot "$Out/after.json"
      $other = @($now.Keys | Where-Object { ($now[$_] -join '|') -cne ($script:snapshot[$_] -join '|') } | ForEach-Object { "$_ was '$($script:snapshot[$_] -join '; ')' and is '$($now[$_] -join '; ')'" })
      Need (-not $other) ($other -join ' / ')
      "the same input sources ($($now.enabled.Count) values), default $($now.default), current $($now.current), $($now.startup.Count) things that start with Windows, no process"
    }

    # What follows changes settings of the machine, or takes the hook away.
    Open-Other
    $null = Bring $script:elsewhere 'for the rest'
    Measure-It 'the program starts again' { "process $(Start-Product)" }
    # Two seconds are what the program has to find out that its hook sees nothing. Held as a whole it looks at nothing either,
    # and has nothing to find out when it goes on.
    foreach ($hang in @('hook', 2500), @('hook', 12000), @('program', 12000)) {
      $who, $long = $hang
      Measure-It "a stand-in for a removed hook: the $who is held for $long ms" {
        $null = Bring $script:elsewhere 'before it'
        # The keys below are for a layout: Pinyin would begin to compose.
        Tap-Once left
        $again, $seen = (Count-Log 'is installed again'), (Keys-Seen)
        $numbers = if ($who -eq 'hook') { Get-HookThread } else { (Get-Process winime).Threads.Id }
        $held = [Diagnostics.Stopwatch]::StartNew()
        $pressed = 0
        try {
          [Lab.Product]::Hold([int[]] $numbers)
          while ($held.ElapsedMilliseconds -lt $long) { Press-Letters 1; $pressed++ }
        } finally { [Lab.Product]::LetGo() }
        $since = [Diagnostics.Stopwatch]::StartNew()
        while ($since.ElapsedMilliseconds -lt 15000 -and (Count-Log 'is installed again') -eq $again) { Press-Letters 1; $pressed++; Pause-For 200 }
        $took = $since.ElapsedMilliseconds
        $now = Keys-Seen
        Tap-Once right
        Tap-Once left
        $lines = Read-Log | Where-Object { $_ -like '*installed again*' -or $_ -like '*missed keys*' } | Select-Object -Last 2
        $is_again = (Count-Log 'is installed again') -gt $again
        Need ($is_again -or $who -ne 'hook') "$pressed letters pressed, and the hook was not installed again"
        $noticed = if ($is_again) { "noticed $took ms after it: $($lines -join '; ')" } else { 'it was not installed again' }
        "$pressed letters pressed, the hook saw $($now - $seen) movements; $noticed; both keys switch"
      }
    }
    foreach ($long in 350, 450, 550) {
      Measure-It "Ctrl and C while the hook is held for $long ms" {
        $null = Bring $script:elsewhere 'before Ctrl and C'
        $thread = Get-HookThread
        Try-Left-Out { [Lab.Product]::HoldLater($thread, 20, $long) }
      }
    }
    # The list of input sources belongs to the person, so only a machine that is thrown away afterwards has it changed.
    if ($env:GITHUB_ACTIONS) {
      # A try that was not measured, whatever the reason, is the last one that changes the list. That holds from the first one on.
      $lost = $script:failed
      Measure-It 'two input methods with one layout' {
        With-Change {
          Tap-Once left
          $null = Set-Tips 'pinyin', 'wubi'
          $took, $why = Wait-Ambiguous $true
          Tap-In-Vain right
          $null = Send-To $script:elsewhere pinyin
          $listed = Ask-Program list
          $both = @($listed.text -split '\r?\n' | Where-Object { $_ -clike "0x$('{0:x8}' -f $layouts.pinyin)  *" })
          Need ($listed.code -eq 0 -and $both.Count -eq 2 -and @($both -clike '*ambiguous*').Count -eq 2 -and @($both -clike '*  slot *').Count -eq 0) "the command list ends with $($listed.code) and says $(In-One-Line $listed.text)"
          $said, $icon = (Ask-Program current), $(if ($script:has_icon) { Read-Icon })
          $now = $said.text
          Need ($said.code -eq 0 -and $now -like '*several input methods*') "the command current ends with $($said.code) and says $now"
          Need ("$now $icon" -notlike "*$($names_of.pinyin)*") "it is still called $now, $icon"
          "noticed $took ms after it was added, without a key and in the same window: $why; the key does nothing; current: $now; icon: $(In-One-Line $icon)"
        } $mending $true
      }
      Measure-It 'one of them again' {
        Stop-When-Broken
        Tap-Once left
        Tap-Once right
        'both keys switch'
      }
      # What cannot be undone is the last thing that is tried. Without the first of a kind the others have nothing they could be
      # compared with. What has nothing to do with the list is tried all the same.
      :changing foreach ($what in $(if ($script:failed -eq $lost) { 'added', 'removed' })) {
        Measure-It "$what, no key" { Try-Changing $what }
        if ($script:failed -ne $lost) { break changing }
        $count = if ($Rounds -lt 5) { 2 } else { $Rounds }
        for ($round = 1; $round -le $count; $round++) {
          # Half of the times at once, and then later and later, but long before a new list can be there.
          $delay = [Math]::Max(0, $round - [Math]::Ceiling($count / 2)) * 30
          Measure-It "$what, right Ctrl, $round" { Try-Changing $what $delay }
          if ($script:failed -ne $lost) { break changing }
        }
      }
      Measure-It 'the input sources after all that' { See-As-Before "$Out/put-back.json" }
      Stop-When-Broken
    } else { 'what changes the list of input sources                NOT TRIED: this is no cloud desktop' }
    Measure-It 'sixteen callers that say nothing' { Try-Silent }
    Measure-It 'the program ends again' { Stop-Product }
    Measure-It 'a key held while the program starts' { Try-Held-At-Start }
    Measure-It 'the program ends once more' { Stop-Product }
    # A second and a half for every key without a pause, and a little too long for every key with time to rest after it.
    Measure-It 'a callback that sleeps for 1500 ms' { Try-Late 1500 0 }
    Measure-It 'a callback that sleeps for 400 ms' { Try-Late 400 500 }
    Measure-It 'a callback that sleeps for 700 ms while Ctrl and C are pressed' { Try-Late-Once }
    $script:folder = "$PWD\product\stall"
    Measure-It 'the hook is taken away: the program starts' { "process $(Start-Product)" }
    for ($round = 1; $round -le $seldom; $round++) {
      foreach ($first in $missed_first) { Measure-It "the hook is taken away, then $first, $round" { Try-Taken $first } }
    }
    Measure-It 'the hook is taken away: the program ends' { Stop-Product }
    $script:folder, $script:program_file = "$PWD\product", 'none now'
    if (-not $script:has_icon) {
      Measure-It 'the program, elevated like the taskbar' { "process $(Start-Product $true)" }
      $script:has_icon = $true
      Measure-Icon $true
      foreach ($name in $hosts) { Measure-Ways $name $look_ways 1 ${function:Try-Look} 'with the icon: ' }
      $null = Bring $script:elsewhere 'after the looks'
      Measure-It 'the icon when something is off' { Try-Refused 'right Shift' }
      foreach ($then in 'is left', 'comes back') { Measure-It "the icon when a window $then" { In-Notepad { param($app) Try-Slow 1000 $then $app } } }
      Measure-It 'the icon when the taskbar only says that it is new' { [Lab.Product]::AnnounceTaskbar(); Pause-For 1000; Test-Icons }
      Measure-It 'the icon in a new taskbar' { Try-New-Taskbar }
      Measure-It 'the elevated program ends' { Stop-Product }
    }
  } finally {
    Get-Process winime -ErrorAction Ignore | Stop-Process -Force
    Copy-Item $log_file, ($log_file -replace 'log.txt$', 'log-before.txt') $Out -ErrorAction Ignore
    if ($script:is_broken) { Measure-It 'the input sources, put back once more' { See-As-Before "$Out/put-back.json" } }
    if ($script:elsewhere) { Measure-It 'the source and the mode from the beginning, at the end' { Restore-Entry } }
    Close-Other
    if ($script:caller) { $script:caller.StandardInput.WriteLine('quit') }
  }
  $groups = $script:rows | Sort-Object { $_.way -like '*watch: *' } -Stable | Group-Object program, way -CaseSensitive
  $groups | ForEach-Object { '{0,-60} right {1} of {2}' -f "$($_.Group[0].program), $($_.Group[0].way), in all", @($_.Group | Where-Object right).Count, $_.Count }
  $wrong = @($script:rows | Where-Object { -not $_.right })
  $script:failed += $wrong.Count
  $watched = @($script:rows | Where-Object way -like '*watch: *')
  "WRONG in all: $($wrong.Count) of $($script:rows.Count), of which $($watched.Count) are switches by somebody else that were only watched"
}
