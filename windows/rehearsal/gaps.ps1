# The questions that the scope of the product left open, tried out from outside like the rest of modes.ps1, which loads this
# file for the parts named below and has the functions for windows, documents and probes. What was typed says what a switch
# did. Only for the cloud desktop: two parts change settings of the machine. No measurement for the protocol.
#
#   same     Two Chinese input methods have one layout number. Which of them does a message with that number select?
#   each     Windows keeps an input method for every window. What does a message do to the window in front and one behind?
#   cut      Something is still being composed when the switch comes. What becomes of it, and of the switch?
#   flicker  What Pinyin answers about its mode while somebody types, and shortly after.
#   english  Pinyin begins in its English mode. In which mode is it after a switch away and back?
#   back     A mode is remembered before a switch away and written back after the switch back. Is it the mode that is typed in?
#   gone     Pinyin and Wubi have one layout number, and one of them is taken out of the list. What is the number worth then?
#   moment-  Somebody switches with a message or with Win and Space, or only types, at the moment Wubi takes the place of Pinyin.
#   unloaded-  Pinyin is taken out of the list, and Windows unloads the layout. What does a request for it do then, and does Pinyin
#            still work once it is back? The three with "exchanged" put Wubi in its place: with the program, with the message alone,
#            and with Pinyin selected before and nothing but typing.
#   swallowed  Another program has a hook in front of the one of the program and keeps a letter for itself. Ctrl with that letter
#            must not switch, and a tap must, whether the mouse moves or not. The letter kept while the mouse moves is only
#            counted. Before the program starts: which event has the time of the last input when Ctrl goes up, and does Windows
#            call the letter down?
#
# modes.ps1 takes only unloaded- and swallowed. The others gave their answers and do not put the input sources back when they
# stop halfway, so nobody can start them any more. They are kept for what was measured with them.

# The same as in modes.ps1, for somebody who loads this file without it and calls one of its functions.
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'this starts only on a machine that GitHub hosts; nothing was done' }

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;

namespace Lab {
  public static class Gaps {
    [DllImport("user32.dll", SetLastError = true)] static extern bool SystemParametersInfoW(uint what, uint number, out int value, uint how);
    [DllImport("user32.dll", SetLastError = true, EntryPoint = "SystemParametersInfoW")] static extern bool SetParameter(uint what, uint number, IntPtr value, uint how);
    [DllImport("user32.dll")] static extern void keybd_event(byte key, byte scan, uint what, IntPtr extra);
    [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr what, IntPtr value, uint how, uint limit, out IntPtr answer);

    // SPI_GETTHREADLOCALINPUTSETTINGS and its counterpart: whether every window keeps an input method of its own.
    public static bool EachWindow() {
      int value;
      if (!SystemParametersInfoW(0x104e, 0, out value, 0)) throw new Win32Exception();
      return value != 0;
    }
    public static void SetEachWindow(bool on) {
      if (!SetParameter(0x104f, 0, new IntPtr(on ? 1 : 0), 3)) throw new Win32Exception();
    }

    [DllImport("user32.dll")] static extern int GetKeyboardLayoutList(int count, [Out] IntPtr[] layouts);
    // The layouts that are loaded, as any program can ask for them at any time.
    public static string Loaded() {
      var layouts = new IntPtr[64];
      int count = GetKeyboardLayoutList(layouts.Length, layouts);
      var names = new List<string>();
      for (int n = 0; n < count; n++) names.Add("0x" + ((uint)layouts[n].ToInt64()).ToString("x8"));
      return string.Join(" ", names.ToArray());
    }
    static Thread observer;
    static volatile bool ends;
    static List<string> loads;
    // Every change of that, with its time.
    public static void ObserveLoaded() {
      loads = new List<string>();
      ends = false;
      observer = new Thread(() => {
        string last = null;
        while (!ends) {
          string now = Loaded();
          if (now != last) loads.Add(DateTime.UtcNow.ToString("o") + " " + now);
          last = now;
          Thread.Sleep(1);
        }
      });
      observer.Start();
    }
    public static string[] LoadedMeanwhile() {
      ends = true;
      observer.Join();
      return loads.ToArray();
    }

    static string Ask(IntPtr input, int command) {
      IntPtr answer;
      var came = SendMessageTimeoutW(input, 0x283, new IntPtr(command), IntPtr.Zero, 2, 500, out answer);
      return came == IntPtr.Zero ? "none" : answer.ToInt64().ToString();
    }

    public static double[] Sent;
    public static int Readings;
    public static double Longest;
    // Sends every key at its time and asks for the mode about once a millisecond, until so long after the last one. Every
    // change of the answer, with the times between which it was asked for. All in milliseconds since the start.
    public static string[] Trace(IntPtr input, double[] times, byte[] keys, byte[] scans, uint[] how, double tail) {
      var seen = new List<string>();
      var clock = Stopwatch.StartNew();
      string last = null;
      double before = 0, after = 0;
      int next = 0;
      Sent = new double[times.Length];
      Readings = 0;
      Longest = 0;
      while (next < times.Length || clock.Elapsed.TotalMilliseconds < Sent[times.Length - 1] + tail) {
        while (next < times.Length && clock.Elapsed.TotalMilliseconds >= times[next]) {
          Sent[next] = Math.Round(clock.Elapsed.TotalMilliseconds, 1);
          keybd_event(keys[next], scans[next], how[next], IntPtr.Zero);
          next++;
        }
        before = clock.Elapsed.TotalMilliseconds;
        Longest = Math.Max(Longest, before - after);
        string now = "(" + Ask(input, 5) + ", " + Ask(input, 1) + ")";
        after = clock.Elapsed.TotalMilliseconds;
        Longest = Math.Max(Longest, after - before);
        Readings++;
        if (now != last) seen.Add(Math.Round(before, 1) + " to " + Math.Round(after, 1) + " ms: " + now);
        last = now;
        while (clock.Elapsed.TotalMilliseconds < after + 1) Thread.SpinWait(50);
      }
      return seen.ToArray();
    }
  }

  // A hook as another program has it: put in after the one of the program and therefore called before it, it keeps one key for
  // itself. Beside it a window that is told of the keyboards without any hook, and a look at the time of the last input: what
  // else could a program see of such a key?
  public static class Kept {
    delegate IntPtr Callback(int code, IntPtr what, IntPtr about);
    [StructLayout(LayoutKind.Sequential)] struct Message { public IntPtr window; public uint message; public IntPtr what, about; public uint time; public int x, y; }
    [StructLayout(LayoutKind.Sequential)] struct Device { public ushort page, usage; public uint how; public IntPtr target; }
    [StructLayout(LayoutKind.Sequential)] struct LastInput { public uint size, time; }
    [DllImport("user32.dll", SetLastError = true)] static extern IntPtr SetWindowsHookExW(int kind, Callback callback, IntPtr module, uint thread);
    [DllImport("user32.dll")] static extern bool UnhookWindowsHookEx(IntPtr hook);
    [DllImport("user32.dll")] static extern IntPtr CallNextHookEx(IntPtr hook, int code, IntPtr what, IntPtr about);
    [DllImport("user32.dll")] static extern int GetMessageW(out Message message, IntPtr window, uint first, uint last);
    [DllImport("user32.dll")] static extern IntPtr DispatchMessageW(ref Message message);
    [DllImport("user32.dll")] static extern bool PostThreadMessageW(uint thread, uint message, IntPtr what, IntPtr about);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern IntPtr GetModuleHandleW(string name);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr CreateWindowExW(uint more, string kind, string title, uint how, int x, int y, int w, int h, IntPtr parent, IntPtr menu, IntPtr module, IntPtr about);
    [DllImport("user32.dll", SetLastError = true)] static extern bool RegisterRawInputDevices(Device[] devices, uint count, uint size);
    [DllImport("user32.dll")] static extern uint GetRawInputData(IntPtr input, uint command, byte[] data, ref uint size, uint header);
    [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref LastInput input);
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);

    static Callback callback;
    static Thread runner;
    static uint thread;
    static volatile int key;
    static volatile bool keeps, keepsReleases;
    static Exception problem;
    // What came of the key and of all the others: to this hook, and to the window.
    public static volatile int Hooked, Swallowed, Raw, RawOthers;

    public static void Begin(int keyToKeep) {
      key = keyToKeep;
      problem = null;
      var is_ready = new ManualResetEvent(false);
      runner = new Thread(() => Run(is_ready));
      runner.Start();
      is_ready.WaitOne();
      if (problem != null) throw problem;
    }
    public static void Keep(bool now) { Keep(now, now); }
    public static void Keep(bool presses, bool releases) { keeps = presses; keepsReleases = releases; Hooked = Swallowed = Raw = RawOthers = 0; }
    public static void End() {
      if (runner == null) return;
      PostThreadMessageW(thread, 0x12, IntPtr.Zero, IntPtr.Zero);
      runner.Join();
      runner = null;
    }
    public static uint LastTime() { var last = new LastInput { size = 8 }; GetLastInputInfo(ref last); return last.time; }
    public static bool IsDown() { return GetAsyncKeyState(key) < 0; }

    static IntPtr OnKey(int code, IntPtr what, IntPtr about) {
      if (code == 0 && Marshal.ReadInt32(about) == key) {
        Hooked++;
        bool isDown = (Marshal.ReadInt32(about, 8) & 0x80) == 0, isKept = isDown ? keeps : keepsReleases;
        Unseen.Add((isKept ? "kept: letter " : "let through: letter ") + (isDown ? "down" : "up"), (uint)Marshal.ReadInt32(about, 12), LastTime());
        if (isKept) { Swallowed++; return new IntPtr(1); }
      }
      return CallNextHookEx(IntPtr.Zero, code, what, about);
    }
    static void Run(ManualResetEvent is_ready) {
      IntPtr hook = IntPtr.Zero;
      try {
        thread = GetCurrentThreadId();
        var window = CreateWindowExW(0, "STATIC", "", 0, 0, 0, 0, 0, new IntPtr(-3), IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
        if (window == IntPtr.Zero) throw new Win32Exception();
        var keyboards = new[] { new Device { page = 1, usage = 6, how = 0x100, target = window } };
        if (!RegisterRawInputDevices(keyboards, 1, (uint)Marshal.SizeOf(typeof(Device)))) throw new Win32Exception();
        callback = OnKey;
        hook = SetWindowsHookExW(13, callback, GetModuleHandleW(null), 0);
        if (hook == IntPtr.Zero) throw new Win32Exception();
      } catch (Exception error) { problem = error; }
      is_ready.Set();
      if (problem != null) return;
      Message message;
      while (GetMessageW(out message, IntPtr.Zero, 0, 0) > 0) {
        if (message.message == 0xff) {
          var data = new byte[128];
          uint size = 128;
          uint header = (uint)(8 + 2 * IntPtr.Size);
          // The key stands six bytes behind the header.
          if (GetRawInputData(message.about, 0x10000003, data, ref size, header) != uint.MaxValue && BitConverter.ToUInt32(data, 0) == 1) {
            if (BitConverter.ToUInt16(data, (int)header + 6) == key) Raw++; else RawOthers++;
          }
        }
        DispatchMessageW(ref message);
      }
      UnhookWindowsHookEx(hook);
    }
  }

  // What a program behind that hook can still tell of a key it is not shown: the time of the last input, and whether Windows
  // calls the key down. The two hooks here stand where those of the program would. They are put in first and called last. What
  // is read is kept as it came: when by one clock, what it was, the time Windows gives the event, and the time of the last
  // input right then. Only the two keys that the script sends are told apart, as Ctrl and the letter. Of everything else that
  // is pressed or moved there is a number and nothing more, and of the mouse no place.
  public static class Unseen {
    delegate IntPtr Callback(int code, IntPtr what, IntPtr about);
    [StructLayout(LayoutKind.Sequential)] struct Message { public IntPtr window; public uint message; public IntPtr what, about; public uint time; public int x, y; }
    [DllImport("user32.dll", SetLastError = true)] static extern IntPtr SetWindowsHookExW(int kind, Callback callback, IntPtr module, uint thread);
    [DllImport("user32.dll")] static extern bool UnhookWindowsHookEx(IntPtr hook);
    [DllImport("user32.dll")] static extern IntPtr CallNextHookEx(IntPtr hook, int code, IntPtr what, IntPtr about);
    [DllImport("user32.dll")] static extern int GetMessageW(out Message message, IntPtr window, uint first, uint last);
    [DllImport("user32.dll")] static extern bool PostThreadMessageW(uint thread, uint message, IntPtr what, IntPtr about);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern IntPtr GetModuleHandleW(string name);
    [DllImport("user32.dll")] static extern void mouse_event(uint what, int x, int y, uint data, IntPtr extra);

    static readonly Stopwatch clock = Stopwatch.StartNew();
    static readonly List<object[]> rows = new List<object[]>();
    static Callback onKey, onMouse;
    static Thread runner, reader, mover;
    static uint thread;
    static int ctrl, letter;
    static volatile bool looks, moves;
    static Exception problem;
    public static volatile int Others, Readings, Moved;
    public static double Longest;

    public static void Add(string what, uint time, uint last) {
      if (!looks) return;
      lock (rows) rows.Add(new object[] { clock.ElapsedTicks * 1000000 / Stopwatch.Frequency, what, time, last });
    }

    public static void Begin(int ctrlKey, int letterKey) {
      ctrl = ctrlKey;
      letter = letterKey;
      problem = null;
      var isReady = new ManualResetEvent(false);
      runner = new Thread(() => Run(isReady));
      runner.Start();
      isReady.WaitOne();
      if (problem != null) throw problem;
    }
    public static void End() {
      if (runner == null) return;
      PostThreadMessageW(thread, 0x12, IntPtr.Zero, IntPtr.Zero);
      runner.Join();
      runner = null;
    }

    // The mouse goes one step to and fro until it is told to stop.
    public static void Move(bool now) {
      moves = false;
      if (mover != null) mover.Join();
      mover = null;
      if (!now) return;
      moves = true;
      Moved = 0;
      mover = new Thread(() => { for (int step = 1; moves; step = -step) { mouse_event(1, step, 0, 0, IntPtr.Zero); Moved++; Thread.Sleep(8); } });
      mover.Start();
    }

    // Looks about once a millisecond until Stop.
    public static void Start(bool withMouse) {
      lock (rows) rows.Clear();
      Others = Readings = 0;
      Longest = 0;
      looks = true;
      reader = new Thread(Look);
      reader.Start();
      Move(withMouse);
    }
    public static object[][] Stop() {
      Move(false);
      looks = false;
      reader.Join();
      lock (rows) return rows.ToArray();
    }
    static void Look() {
      uint? last = null;
      bool? down = null;
      double before = clock.Elapsed.TotalMilliseconds;
      while (looks) {
        uint now = Kept.LastTime();
        bool isDown = Kept.IsDown();
        if (now != last) Add("read: last input", 0, now);
        if (isDown != down) Add(isDown ? "read: letter is down" : "read: letter is not down", 0, now);
        last = now;
        down = isDown;
        Readings++;
        double at = clock.Elapsed.TotalMilliseconds;
        if (Readings > 1) Longest = Math.Max(Longest, at - before);
        before = at;
        while (clock.Elapsed.TotalMilliseconds < at + 1) Thread.SpinWait(50);
      }
    }

    static IntPtr OnKey(int code, IntPtr what, IntPtr about) {
      if (code == 0) {
        uint last = Kept.LastTime();
        int key = Marshal.ReadInt32(about), how = Marshal.ReadInt32(about, 8);
        bool isDown = (how & 0x80) == 0;
        if ((how & 0x10) == 0 || key != ctrl && key != letter) Others++;
        else Add("seen: " + (key == ctrl ? "Ctrl " : "letter ") + (isDown ? "down" : "up"), (uint)Marshal.ReadInt32(about, 12), last);
        // Comes back to this thread once Windows has the answer of this hook.
        if (key == ctrl && !isDown) PostThreadMessageW(thread, 0x8000, IntPtr.Zero, IntPtr.Zero);
      }
      return CallNextHookEx(IntPtr.Zero, code, what, about);
    }
    static IntPtr OnMouse(int code, IntPtr what, IntPtr about) {
      if (code == 0) {
        if ((Marshal.ReadInt32(about, 12) & 1) == 0) Others++;
        else Add("seen: mouse", (uint)Marshal.ReadInt32(about, 16), Kept.LastTime());
      }
      return CallNextHookEx(IntPtr.Zero, code, what, about);
    }
    static void Run(ManualResetEvent isReady) {
      IntPtr keys = IntPtr.Zero, mouse = IntPtr.Zero;
      thread = GetCurrentThreadId();
      onKey = OnKey;
      onMouse = OnMouse;
      keys = SetWindowsHookExW(13, onKey, GetModuleHandleW(null), 0);
      if (keys == IntPtr.Zero) problem = new Win32Exception();
      else {
        mouse = SetWindowsHookExW(14, onMouse, GetModuleHandleW(null), 0);
        if (mouse == IntPtr.Zero) { problem = new Win32Exception(); UnhookWindowsHookEx(keys); }
      }
      isReady.Set();
      if (problem != null) return;
      Message message;
      while (GetMessageW(out message, IntPtr.Zero, 0, 0) > 0) if (message.message == 0x8000) Add("after: Ctrl up", 0, Kept.LastTime());
      UnhookWindowsHookEx(keys);
      UnhookWindowsHookEx(mouse);
    }
  }
}
'@

$tips = [ordered]@{
  pinyin = '0804:{81D4E9C9-1D3B-41BC-9E6C-4B40BF79E35E}{FA550B04-5AD7-411F-A5AC-CA038EC515D7}'
  wubi = '0804:{6A498709-E00B-4C45-A018-8F9E4081AE40}{82590C13-F4DD-44F4-BA1D-8667246FDF8E}'
}
$space = , (0x20, 0x39)

# Types keys and gives what they added to the text, once it has stayed the same for a second and may be all of it. An editor
# can take many seconds before its file has it, so a text that is not what was looked for is waited on to the end.
function Type-Keys($app, $keys, $before, $enough) {
  if ($null -eq $before) { throw 'its text cannot be read' }
  foreach ($key in $keys) {
    Need-Front $app 'keys'
    Press $key[0] $key[1]
    Pause-For 80
  }
  $added, $same = $null, 0
  for ($n = 0; $n -lt 60; $n++) {
    Pause-For 250
    $after = Read-App $app
    $now = if ($null -ne $after -and $after.StartsWith($before, [StringComparison]::Ordinal)) { $after.Substring($before.Length) }
    $same = if ($null -ne $now -and $now -ceq $added) { $same + 1 } else { 0 }
    $added = $now
    if ($same -ge 4 -and (& $enough $added)) { break }
  }
  Record @{ cell = $script:cell; step = 'keys'; before = $before; after = $after; waits = $n }
  if ($null -eq $added) { throw 'the text from before the keys cannot be read any more' }
  $added
}

# The probe, and whatever comes out of it.
function Type-Any($app) { Type-Into $app (Read-App $app) $false $true }

function Post-To($app, $source) { $null = [Lab.Native]::PostMessageW($app.top, 0x50, 0, $layouts[$source]) }

# A window of the tool that stands for something else the person has open.
function Open-Other {
  $window = Open cmdime-other
  $script:other = $window
  $script:elsewhere = [pscustomobject]@{ name = 'lab'; top = Top $window; window = $window }
}
function Close-Other {
  if ($script:other) { $script:other.StandardInput.WriteLine('{"ask":"quit"}') }
  $script:other = $script:elsewhere = $null
}

# What a person does to change the input source, until the window has the one that is wanted. Where one press only goes to
# and fro between two sources, more presses while Win is held get to the others.
function Press-WinSpace($reached) {
  for ($n = 1; $n -le 14; $n++) {
    [Lab.Native]::keybd_event(0x5b, 0x5b, 1, 0)
    Pause-For 50
    for ($press = 0; $press -le [Math]::Max(0, $n - 7); $press++) { Press 0x20 0x39; Pause-For 50 }
    [Lab.Native]::keybd_event(0x5b, 0x5b, 3, 0)
    Pause-For 1500
    if (& $reached) { return $n }
  }
  throw 'Win and Space did not get to the source that was wanted'
}

# ---- same

# Which of the two is active in a window of the tool, by the identity it reads on its own thread.
function Name-Of($app) {
  $service = (Inside $app.window).service
  $known = $tips.Keys | Where-Object { $service -like "*$($tips[$_].Substring(6, 36))*" }
  if ($known) { $known } else { "neither: $service" }
}

# What the keys w, q and space give in Wubi, where they are the code of one character, was looked at in a window of the tool,
# which knows what is active. In Pinyin they give other characters. A layout leaves the letters.
$script:gives = @{}
$tip_keys = (0x57, 0x11), (0x51, 0x10), (0x20, 0x39)
function Tell-Tip($app) {
  $kind = { param($text) if ($text -ceq 'wq ') { 'layout' } elseif ($text -ceq $script:gives.wubi) { 'wubi' } elseif ($text -match '^[\u4e00-\u9fff]+$') { 'pinyin' } }
  $script:gave = Type-Keys $app $tip_keys (Read-App $app) $kind
  $is = & $kind $script:gave
  if ($is) { $is } else { "neither: $script:gave" }
}

# Looks at that. The two must differ, and the answer must be the same every time.
function Learn-Tips {
  $script:gives = @{}
  $found = @{}
  foreach ($name in 'pinyin', 'wubi', 'pinyin', 'wubi') {
    Call-Tip $script:elsewhere $name
    $is = Name-Of $script:elsewhere
    if ($is -ne $name) { throw "the call to $name left $is active" }
    $text = Type-Keys $script:elsewhere $tip_keys (Read-App $script:elsewhere) { $args[0] -match '[\u4e00-\u9fff]$' }
    if ($text -notmatch '^[\u4e00-\u9fff]+$') { throw "$name gave '$text'" }
    if ($found[$name] -and $found[$name] -cne $text) { throw "$name gave '$($found[$name])' and then '$text'" }
    $found[$name] = $text
  }
  if ($found.pinyin -ceq $found.wubi) { throw "both gave '$($found.wubi)'" }
  $script:gives = $found
  "wq gives $($found.pinyin) in Pinyin and $($found.wubi) in Wubi"
}

# Puts both into the list of the languages, in this order.
function Set-Tips($order) {
  Need ($script:is_owed -and -not $script:is_broken) 'the input sources are changed only inside With-Change'
  $change = '$list = Get-WinUserLanguageList; $tips = ($list | Where-Object LanguageTag -like ''zh-Hans*'').InputMethodTips; $tips.Clear(); ' +
    (($order | ForEach-Object { '$tips.Add(''' + $tips[$_] + '''); ' }) -join '') +
    'Set-WinUserLanguageList $list -Force; (Get-WinUserLanguageList | Where-Object LanguageTag -like ''zh-Hans*'').InputMethodTips -join '' '''
  powershell -NoProfile -Command $change
}

# Makes one of the two the active one, by the call that says which. It reaches every window.
function Call-Tip($app, $name) {
  $null = Bring $app "to select $name"
  $null = Send-To $app us
  Renew-Caller
  $script:called = Tell $script:caller $name
  for ($n = 0; $n -lt 40 -and [Lab.Native]::LayoutOf($app.top) -ne $layouts.pinyin; $n++) { Pause-For 125 }
  $null = Rest $app "the call to $name"
  Need-Front $app "to select $name"
}

# The same, and typing proves it.
function Select-Tip($app, $name) {
  Call-Tip $app $name
  $is = Tell-Tip $app
  if ($is -ne $name) { throw "the call to $name gave $script:called, and then it typed as $is" }
}

function Try-Same($app, $way) {
  $from, $last, $else = $way -split ', '
  $last = $last -replace '^last '
  if ($from -eq 'new') {
    Select-Tip $script:elsewhere $last
    $app = $script:document = Open-Any $script:host_name
    First-Key $app
  } else {
    Select-Tip $app $last
    if ($else) {
      $wanted = $else -replace ' elsewhere$'
      $null = Bring $script:elsewhere 'elsewhere'
      $null = Press-WinSpace { (Name-Of $script:elsewhere) -eq $wanted }
      $came = Bring $app 'back again'
    }
    if ($from -eq 'us') { $null = Send-To $app us }
  }
  Need-Front $app 'the switch'
  Post-To $app pinyin
  for ($n = 0; $n -lt 40 -and [Lab.Native]::LayoutOf($app.top) -ne $layouts.pinyin; $n++) { Pause-For 125 }
  $has = Rest $app 'switched'
  $named = if ($app.name -eq 'lab') { Name-Of $app }
  $typed = Tell-Tip $app
  Keep-Row ([ordered]@{
    cell = $script:cell; step = 'result'; program = $app.name; way = $script:way; came_back_to = $came.layout
    layout = $has.layout; named = $named; typed = $typed; text = $script:gave
  })
  "layout $($has.layout), $(if ($named) { "named $named, " })types as $typed"
}

# ---- each

# What a window has and types once it is in front again.
function See-Again($app, $step) {
  $seen = Bring $app $step
  [ordered]@{ layout = $seen.layout; typed = Type-Any $app }
}

function Try-Each($app, $way) {
  $setting = [Lab.Gaps]::EachWindow()
  $begin, $to = if ($way -like '*to us') { 'pinyin', 'us' } else { 'us', 'pinyin' }
  $first, $second = if ($way -like 'behind*') { $app, $script:elsewhere } else { $script:elsewhere, $app }
  foreach ($one in $first, $second) {
    $null = Bring $one 'to begin with'
    if ($begin -eq 'pinyin') { $null = Send-To $one us }
    $null = Send-To $one $begin
  }
  $had = [ordered]@{ this = (Outside $app.top).layout; other = (Outside $script:elsewhere.top).layout }
  if ($way -like 'behind*') {
    Post-To $app $to
    Pause-For 3000
    $after = [ordered]@{ this = (Outside $app.top).layout; other = (Outside $script:elsewhere.top).layout }
    $in_front = [ordered]@{ layout = $after.other; typed = Type-Any $script:elsewhere }
    $this = See-Again $app 'in front now'
    $other = See-Again $script:elsewhere 'the other again'
  } else {
    $switched = [Lab.Native]::AskFor($app.top, $layouts[$to])
    $null = Rest $app 'switched'
    $after = [ordered]@{ this = (Outside $app.top).layout; other = (Outside $script:elsewhere.top).layout }
    $in_front = [ordered]@{ layout = $after.this; typed = Type-Any $app }
    $other = See-Again $script:elsewhere 'the other'
    $this = See-Again $app 'back again'
  }
  Keep-Row ([ordered]@{
    cell = $script:cell; step = 'result'; program = $app.name; way = $script:way; each_window = $setting; switched_ms = $switched
    had = $had; after = $after; in_front = $in_front; other = $other; this = $this
  })
  "had $($had.this) and $($had.other), after it $($after.this) and $($after.other); in front $($in_front.typed); the other then $($other.layout) $($other.typed); this one in front again $($this.layout) $($this.typed)"
}

# ---- cut

function Try-Cut($app, $way) {
  Begin-Chinese $app
  $before = Read-App $app
  if ($null -eq $before) { throw 'its text cannot be read' }
  foreach ($key in $probe[0..4]) {
    Need-Front $app 'letters'
    Press $key[0] $key[1]
    Pause-For 80
  }
  Pause-For 500
  $during = Read-App $app
  $preedit = if ($app.name -eq 'lab') { (Ask $app.window composing).preedit }
  if ($app.name -eq 'lab' -and -not $preedit) { throw 'nothing is being composed' }
  Need-Front $app 'the switch'
  $what, $wait = $way -split '; '
  if ($what -match '^(left|right) Ctrl') { Press-Single $Matches[0] }
  if ($what -like '*message to us') { Post-To $app us }
  if ($what -like '*message to pinyin') { Post-To $app pinyin }
  if ($what -eq 'Win and Space') { $presses = Press-WinSpace { [Lab.Native]::LayoutOf($app.top) -eq $layouts.us } }
  $at = $null
  if ($wait -eq 'rest') { $null = Rest $app 'switched'; $at = Read-App $app }
  # Away from Pinyin the probe tells whether the switch was made. In Pinyin a space ends what is being composed.
  $added = if ($what -like '*to us' -or $what -eq 'Win and Space') {
    Type-Keys $app $probe $before { $args[0] -cmatch 'nihao $' }
  } else {
    Pause-For 500
    Type-Keys $app $space $before { $args[0] -ceq '你好' }
  }
  $end = Rest $app 'at the end'
  Keep-Row ([ordered]@{
    cell = $script:cell; step = 'result'; program = $app.name; way = $way; during = $during; was_readable = $null -ne $during
    preedit = $preedit; presses = $presses; at_rest = $(if ($null -ne $at) { $at.Substring([Math]::Min($before.Length, $at.Length)) })
    before = $before; typed = $added; layout = $end.layout
  })
  "added '$added', at the end $($end.layout)"
}

# ---- flicker

# Keys at their times, and what Pinyin answers meanwhile. A way is written like "Chinese; nihao_; 80; Ctrl": the mode, the
# keys with _ for the space bar, the milliseconds from one to the next, and what follows them.
function Try-Flicker($app, $way) {
  $mode, $word, $gap, $then = $way -split '; '
  $codes = @{ n = 0x4e, 0x31; i = 0x49, 0x17; h = 0x48, 0x23; a = 0x41, 0x1e; o = 0x4f, 0x18; _ = 0x20, 0x39 }
  if ($script:mode_now -ne $mode) {
    Begin-Chinese $app
    if ($mode -eq 'English') {
      Press 0xa0 0x2a
      $null = Rest $app 'after Shift'
      if ((Type-Into $app) -ne 'English') { throw 'Shift did not make Pinyin type English' }
    }
    $script:mode_now = $mode
  }
  $had = Rest $app 'before the keys'
  $before = Read-App $app
  Need-Front $app 'keys'
  $times, $keys, $scans, $how, $time = @(), @(), @(), @(), 20
  foreach ($letter in $word.ToCharArray()) {
    $key, $scan = $codes["$letter"]
    $times += $time, ($time + [Math]::Min(20, $gap / 2)); $keys += $key, $key; $scans += $scan, $scan; $how += 0, 2
    $time += [int] $gap
  }
  if ($then -eq 'Ctrl') { $times += $time, ($time + 60); $keys += 0xa2, 0xa2; $scans += 0x1d, 0x1d; $how += 0, 2 }
  $seen = [Lab.Gaps]::Trace([Lab.Native]::InputWindowOf($app.top), $times, $keys, $scans, $how, 700)
  $sent, $readings, $longest = [Lab.Gaps]::Sent, [Lab.Gaps]::Readings, [Lab.Gaps]::Longest
  Need-Front $app 'after the keys'
  # What had been typed was in this mode, whatever was answered.
  $wanted = if ($mode -eq 'Chinese') { '你好' } else { 'nihao ' }
  $typed = Type-Keys $app $(if ($word -notlike '*_') { , $space }) $before { $args[0] -ceq $wanted }
  if ($typed -cne $wanted) { $script:mode_now = $null; throw "in the $mode mode the keys gave '$typed'" }
  Keep-Row ([ordered]@{
    cell = $script:cell; step = 'result'; program = $app.name; way = $way; had = Show $had; typed = $typed
    sent = $sent; seen = $seen; readings = $readings; longest_ms = [Math]::Round($longest, 1)
  })
  "$readings readings, at most $([Math]::Round($longest, 1)) ms apart: $($seen -join '; ')"
}

# ---- english

$settings_of_pinyin = 'HKCU:\Software\Microsoft\InputMethod\Settings\CHS'

function New-Mode {
  $app = Open-Any lab
  try { First-Key $app; $null = Send-To $app pinyin; Type-Any $app } finally { Close-Any $app }
}

# The page of the settings has "default mode"; how it is stored is not documented. A value counts when a new window then
# begins in English.
function Make-English {
  $had = Get-ItemProperty $settings_of_pinyin -ErrorAction Ignore
  $names = @($had.PSObject.Properties | Where-Object Name -notlike 'PS*' | ForEach-Object { "$($_.Name)=$($_.Value)" })
  Record @{ cell = $script:cell; step = 'settings'; values = $names }
  $new = New-Mode
  if ($new -ne 'Chinese') { throw "a new window typed $new before anything was changed" }
  $null = New-Item $settings_of_pinyin -Force:(-not (Test-Path $settings_of_pinyin)) -ErrorAction Ignore
  foreach ($value in 1, 0, 2) {
    $null = New-ItemProperty $settings_of_pinyin -Name 'Default Mode' -PropertyType DWord -Value $value -Force
    foreach ($restart in $false, $true) {
      if ($restart) { Get-Process ChsIME -ErrorAction Ignore | Stop-Process -Force -ErrorAction Ignore; Pause-For 5000 }
      $new = New-Mode
      Record @{ cell = $script:cell; step = 'tried'; value = $value; restarted = $restart; typed = $new }
      if ($new -eq 'English') { return "Default Mode = $value$(if ($restart) { ' and new processes' })" }
    }
  }
  throw 'no value made a new window begin in English'
}

# Pinyin in this mode, as typing says. What it answers then.
function Enter-Mode($app, $wanted) {
  $null = Send-To $app us
  $null = Send-To $app pinyin
  for ($n = 0; (Type-Into $app) -ne $wanted; $n++) {
    if ($n -eq 2) { throw "Shift did not make Pinyin type $wanted" }
    Need-Front $app Shift
    Press 0xa0 0x2a
    $null = Rest $app 'after Shift'
  }
  Rest $app 'to remember'
}

function Try-English($app, $way) {
  $kept = $null
  if ($way -ne 'new') {
    $kept = Enter-Mode $app ($way -replace '^left in ')
    $null = Send-To $app us
  }
  Need-Front $app 'the switch'
  $switched = [Lab.Native]::AskFor($app.top, $layouts.pinyin)
  if ($null -eq $switched) { throw 'the message did not switch it' }
  [Lab.Native]::Watch($app.top, $switched + 1500)
  $seen = @([Lab.Native]::Seen)
  $came = Rest $app 'switched back'
  $typed = Type-Any $app
  Keep-Row ([ordered]@{
    cell = $script:cell; step = 'result'; program = $app.name; way = $way; kept = $(if ($kept) { Show $kept }); switched_ms = $switched
    seen = $seen; came = Show $came; typed = $typed
  })
  "$(if ($kept) { "left with $(Show $kept), " })came back to $(Show $came), types $typed; $($seen -join '; ')"
}

# ---- back

# What a program would do that keeps the mode of a window over a switch away and back: remember what Pinyin answers, wait
# after the way back until it answers something else and stays with it, or until the limit is up, and write what it
# remembered if the answer is not the same then. "Not written" leaves the writing out. "After Shift" is no switch: Shift
# changes the mode, and the one from before is written. A program without more rights than the window writes.
function Try-Back($app, $way) {
  $wanted = if ($way -like '*Chinese*') { 'Chinese' } else { 'English' }
  $kept = Enter-Mode $app $wanted
  $remembered = "0x08040804 $(Show $kept)"
  $switched, $said = $null, $null
  if ($way -like '*after Shift') {
    Need-Front $app Shift
    Press 0xa0 0x2a
    $null = Rest $app 'after Shift'
    if ((Type-Into $app) -eq $wanted) { throw 'Shift did not change the mode' }
    [Lab.Native]::Seen.Clear()
    [Lab.Native]::Last = $null
    [Lab.Native]::Watch($app.top, [Lab.Native]::Now() + 1)
  } else {
    $null = Send-To $app us
    Need-Front $app 'the switch'
    $switched = [Lab.Native]::AskFor($app.top, $layouts.pinyin)
    if ($null -eq $switched) { throw 'the message did not switch it' }
    do {
      $was = [Lab.Native]::Last
      [Lab.Native]::Watch($app.top, [Lab.Native]::Now() + 1)
      $is = [Lab.Native]::Last
    } until (($is -cne $remembered -and $is -ceq $was) -or [Lab.Native]::Now() -ge $switched + $Limit)
  }
  $different = [Lab.Native]::Last -cne $remembered
  if ($different -and $way -notlike '*not written') {
    $said = Tell $script:writer "write`t$([long] $app.top)`t$($kept.open)`t$($kept.conversion)"
    [Lab.Native]::Seen.Add("$([Lab.Native]::Now()) ms: written")
  }
  [Lab.Native]::Watch($app.top, [Lab.Native]::Now() + $Later)
  $typed = Type-Any $app
  $end = Rest $app 'at the end'
  $seen = @([Lab.Native]::Seen)
  $row = [ordered]@{
    cell = $script:cell; step = 'result'; program = $app.name; way = $script:way; wanted = $wanted; kept = Show $kept; switched_ms = $switched
    different = $different; said = $said; seen = $seen; typed = $typed; end = Show $end; right = $typed -ceq $wanted
  }
  # In another layout the probe comes out in English whatever the mode is.
  $strayed = @($seen) + "end: $($end.layout) " | Where-Object { $_ -notlike '*: 0x08040804 *' -and $_ -notlike '* ms: written' } | Select-Object -First 1
  if ($strayed) { Record $row; throw "Pinyin did not stay active: $strayed" }
  Keep-Row $row
  "remembered $(Show $kept), $(if ($said) { "wrote it: $said" } elseif ($different) { 'did not write it' } else { 'nothing to write' }), types $typed; $($seen -join '; ')"
}

# ---- gone

# One of the two is taken out of the list of the person, and Pinyin stays or comes back. Then the message goes to a window
# that was there, Win and Space go to the same window, and the message to a new one. At the end Pinyin is called by its name,
# as somebody does who picks it from the list of Windows, and the message is tried once more. "Exchanged" puts Wubi in the
# place of Pinyin in one step, and then Pinyin back in the place of Wubi.
function See-Number($app, $by) {
  try {
    $null = Send-To $app us
    if ($by -eq 'Win and Space') { $null = Press-WinSpace { [Lab.Native]::LayoutOf($app.top) -eq $layouts.pinyin } } else { $null = Send-To $app pinyin }
    # Letters come out of a layout and out of the English mode of Pinyin alike.
    $types = Tell-Tip $app
    if ($types -eq 'layout') { "letters, answers $(Show (Outside $app.top))$(if ($app.name -eq 'lab') { ", named $(Name-Of $app)" })" } else { $types }
  } catch { "$_" }
}

function Set-Only($order) {
  $null = Set-Tips $order
  Pause-For 5000
  # Asked right after the change it says nothing.
  $now = powershell -NoProfile -Command '(Get-WinUserLanguageList | Where-Object LanguageTag -like ''zh-Hans*'').InputMethodTips -join '' '''
  Record @{ cell = $script:cell; step = 'list'; wanted = $order -join ' '; now = "$now" }
}

function Try-Gone($way) {
  $app = $script:elsewhere
  $null = Bring $app 'to begin with'
  if ($way -like 'exchanged*') {
    Set-Only @('pinyin')
    Select-Tip $app pinyin
    $null = Send-To $app us
    if ($way -like '*messages all the while*') {
      $change = Start-Process powershell -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', ('$list = Get-WinUserLanguageList; $tips = ($list | Where-Object LanguageTag -like ''zh-Hans*'').InputMethodTips; $tips.Clear(); $tips.Add(''' + $tips.wubi + '''); Set-WinUserLanguageList $list -Force')
      while (-not $change.HasExited) { Post-To $app pinyin; Pause-For 20 }
      Pause-For 5000
    } else {
      Set-Only @('wubi')
      if ($way -like '*Wubi used*') { $between = See-Number $app message }
    }
  } else {
    Set-Only 'pinyin', 'wubi'
    Select-Tip $app $(if ($way -like 'Pinyin last*') { 'pinyin' } else { 'wubi' })
    if ($way -notlike '*still active') { $null = Send-To $app us }
  }
  Set-Only @('pinyin')
  $left = [ordered]@{ layout = (Outside $app.top).layout; named = Name-Of $app }
  $null = Bring $app 'after the change'
  $message = See-Number $app message
  $keys = See-Number $app 'Win and Space'
  $script:document = Open-Any notepad
  try { First-Key $script:document; $new = See-Number $script:document message } finally { Close-Any $script:document; $script:document = $null }
  $null = Bring $app 'to call it'
  $called = try { Call-Tip $app pinyin; Tell-Tip $app } catch { "$_" }
  $again = See-Number $app message
  Keep-Row ([ordered]@{
    cell = $script:cell; step = 'result'; program = 'lab'; way = $script:way; between = $between; left = $left; message = $message; by_keys = $keys; new = $new; called = $called; again = $again
    typed = "message $message, Win and Space $keys, new window $new, called $called, message again $again"
  })
  "$(if ($between) { "between $between, " })it was left with $($left.layout) $($left.named); $($script:rows[-1].typed)"
}

# Pinyin does not type Chinese after a change. Nothing more is tried then, and that holds for whoever looks for the reason too:
# this only asks. No key goes out, no window is opened, nothing is selected and no process is ended.
function See-Broken($app, $row) {
  $script:is_broken = $true
  $row.left = try {
    [ordered]@{ window = Outside $app.top; named = Name-Of $app; processes = @(Get-Process ChsIME, ctfmon, TextInputHost -ErrorAction Ignore | ForEach-Object { "$($_.Name) $($_.Id)" }) }
  } catch { "$_" }
}

# ---- moment

# Wubi takes the place of Pinyin in one step. Somebody taps at the first sign of that and goes on typing, and then Pinyin
# comes back. Once Pinyin typed letters in every window after that, however it was selected. Does it take a message for that,
# or any switch, or the typing alone? The program is not there; the message is the one it sends. It has the functions of
# product.ps1 for keys that come at a time.
function Try-Moment($way) {
  $app = $script:watched = $script:elsewhere
  $null = Bring $app 'to begin with'
  $null = Send-To $app us
  if ($way -eq 'keys alone') { $null = Send-To $app pinyin }
  $steps = Get-Script 'tap' right 10
  $tap = $steps[0..1]
  $letters = $steps[2..($steps.Count - 1)] | ForEach-Object { , (($_[0] - 70), $_[1]) }
  $before = Read-App $app
  $host_programs = { @(Get-Process ChsIME, ctfmon, TextInputHost -ErrorAction Ignore | Sort-Object Id | ForEach-Object { "$($_.Name) $($_.Id)" }) -join ', ' }
  $had = & $host_programs
  $change = Start-Change exchanged
  try {
    Need-Front $app 'the change'
    [Lab.Moments]::Begin($places)
    try {
      $null = $sign.Set()
      if (-not [Lab.Moments]::Any.WaitOne(15000)) { throw 'nothing changed' }
      Play $tap
      if ($way -eq 'message') { Post-To $app pinyin }
      if ($way -eq 'Win and Space') { Play ((0, (0x5b, 0x5b, 1)), (50, (0x20, 0x39, 0)), (50, (0x20, 0x39, 2)), (100, (0x5b, 0x5b, 3))); Pause-For 50 }
      Play $letters
      End-Change $change
    } finally { $null = [Lab.Moments]::End() }
    Pause-For 3000
    $after = Read-App $app
    $typed = if ($null -ne $after -and $after.StartsWith($before, [StringComparison]::Ordinal)) { $after.Substring($before.Length) } else { "another text: $after" }
    $has = (Outside $app.top).layout
  } finally { Stop-Change $change }
  Set-Only @('pinyin')
  $null = Bring $app 'with Pinyin again'
  $then = See-Number $app message
  $row = [ordered]@{ cell = $script:cell; step = 'result'; program = 'lab'; way = $way; at_once = $typed; layout = $has; then = $then; had = $had; has = & $host_programs; typed = "$typed ($has), then $then" }
  if ($then -ne 'pinyin') { See-Broken $app $row }
  Keep-Row $row
  $row.typed
}

function Measure-Moment {
  $script:caller, $script:writer, $script:program, $script:rows, $script:document, $script:is_owed, $script:is_broken = $null, $null, '', @(), $null, $false, $false
  $changes.exchanged = '$tips = ($list | Where-Object LanguageTag -like ''zh-Hans*'').InputMethodTips; $tips.Clear(); $tips.Add(''' + $tips.wubi + ''')'
  Measure-It 'the program that opens the others' { $script:program = Build-Caller; 'built' }
  Open-Other
  try {
    Measure-It 'both of them' {
      $null = Set-Tips 'pinyin', 'wubi'
      for ($n = 1; $true; $n++) { try { return Learn-Tips } catch { if ($n -eq 6) { throw }; Pause-For 5000 } }
    }
    Measure-It 'Pinyin alone' { Set-Only @('pinyin'); Select-Tip $script:elsewhere pinyin; 'Pinyin types Chinese' }
    $way = $Part -replace '^moment-' -creplace 'Win-and-Space', 'Win and Space' -creplace 'keys-alone', 'keys alone'
    # Once it is broken whatever follows would say nothing about its own way.
    for ($round = 1; $round -le 12 -and -not $script:is_broken; $round++) { $script:way = $way; Measure-It "$way, $round" { Try-Moment $way } }
  } finally {
    Measure-It 'a keyboard layout at the end' { $null = Bring $script:elsewhere end; $null = Send-To $script:elsewhere us; 'selected' }
    Close-Other
    if ($script:caller) { $script:caller.StandardInput.WriteLine('quit') }
  }
  $script:rows | Group-Object way, then, at_once -CaseSensitive | ForEach-Object { "$($_.Count) x $($_.Name)" }
}

# ---- unloaded

# Pinyin is taken out of the list of the person, or Wubi takes its place, and so many milliseconds after the first sign of that
# somebody asks for the layout of Pinyin and types. Then Pinyin comes back. "Nothing" only types, so it says what the change does
# alone. "Program" and "exchanged" have the program there and tap right Ctrl; the others send its message themselves. What a tap
# comes to is judged as in product.ps1, against what the change does to the input sources without a key. Windows loses some of
# the letters now and then, also without the program; then nobody can say what the tap did. It is counted apart, never as
# right, and tried again. However a try ends, the input sources are put back and Pinyin has to type Chinese again.
function Try-Unloaded($way, $delay) {
  $app = $script:watched = $script:elsewhere
  $null = Bring $app 'to begin with'
  $null = Send-To $app pinyin
  Begin-With $app us
  # With the letters 80 ms after its release, a tap planned for 150 or 200 ms after the change left nothing but the space in 24 of
  # 103 tries, one planned for 0 to 120 ms in none of 200. When the letters really went out is known for 51 of these only: at 261
  # to 283 ms after 120, and at 292 to 346 ms after 150 and 200. What takes the letters is not known. After these two the
  # letters now come 10 ms after the release, which is another condition and is counted by itself.
  $gap = if ($delay -in 150, 200) { 10 } else { 80 }
  $steps = Get-Script 'tap' right $gap
  $letters = $steps[2..($steps.Count - 1)] | ForEach-Object { , (($_[0] - 60), $_[1]) }
  if ($way -eq 'exchanged-keys') { Begin-With $app pinyin }
  $before = Read-App $app
  $has_program = $way -in 'program', 'exchanged'
  $asked = if ($has_program) { (See-Program).asked }
  $is_tap = $has_program -and $null -ne $delay
  # What the try comes to is written down before anything is put back, and what comes of that is a row of its own. The row is
  # there before a key goes out, and takes in everything as soon as it is known. Whatever ends the try, somebody who stops the
  # script as well, the row is written with what is known by then, and with the reason when it failed.
  $row = [ordered]@{
    cell = $script:cell; step = 'try'; program = 'lab'; way = $way; delay = $delay; gap = $gap; at = $null; was_loaded = $null; at_once = $null; layout = $null
    before = $before; after = $null; sources = $null; places = $null; loaded = $null; asked = $null
  }
  $has_keys, $is_through = ($null -ne $delay), $false
  if ($has_keys) { $row.shown, $row.sent, $row.moment, $row.pressed = $null, $null, $null, $null }
  $moment, $at, $had, $pressed, $sent = $null, $null, $null, $null, $null
  # None of the try before, should this one end before its keys.
  [Lab.Product]::Sent = [double[]] @()
  $null = With-Change {
    $change = Start-Change $(if ($way -like 'exchanged*') { 'exchanged' } else { 'removed' })
    try {
      Need-Front $app 'the change'
      [Lab.Moments]::Begin($places)
      [Lab.Gaps]::ObserveLoaded()
      [Lab.Product]::BeginLook()
      try {
        $null = $sign.Set()
        if (-not [Lab.Moments]::Any.WaitOne(15000)) { throw 'nothing changed' }
        $moment = Read-Time ([Lab.Moments]::Seen[0])
        if ($delay) { Pause-For $delay }
        $at = [Math]::Round(([DateTime]::UtcNow - $moment).TotalMilliseconds)
        $had = [Lab.Gaps]::Loaded()
        # The times of the keys are counted from right before the first of them.
        if ($null -eq $delay) { } elseif ($has_program) { $pressed = [DateTime]::UtcNow; Play $steps } else {
          # As long as the tap takes that the others make.
          Pause-For 60
          if ($way -notin 'nothing', 'exchanged-keys') { Post-To $app pinyin }
          $pressed = [DateTime]::UtcNow
          Play $letters
        }
        End-Change $change
        Pause-For 3000
      } catch {
        # It failed, and what the keys came to by then can be read all the same.
        $row.why = "$_"
        Pause-For 3000
      } finally {
        $row.places, $row.loaded, $shown = [Lab.Moments]::End(), [Lab.Gaps]::LoadedMeanwhile(), @([Lab.Product]::EndLook())
        $row.at = $at
        if ($null -ne $had) { $row.was_loaded = $had -like '*0x08040804*' }
        if ($has_keys) {
          $row.shown = $shown
          if ($moment) { $row.moment = $moment.ToString('o') }
          # The times are those of these very keys also when they broke off in the middle.
          if ($pressed) { $row.pressed = $pressed.ToString('o'); $row.sent = $sent = [Lab.Product]::Sent }
        }
      }
      $row.after = $after = Read-App $app
      $row.at_once = $typed = if ($null -ne $after -and $after.StartsWith($before, [StringComparison]::Ordinal)) { $after.Substring($before.Length) } else { "another text: $after" }
      $row.layout = $has = (Outside $app.top).layout
      $row.sources = $sources = Read-Sources "$Out/$way.json"
      if ($has_program) { $row.asked = $asked = (See-Program).asked - $asked }
      if ($row.why) { throw $row.why }
      if ($is_tap) {
        $row.changed = Compare-Sources $without_key[$way] $sources
        foreach ($one in (Judge-Tap $moment $pressed $sent $typed ([Convert]::ToInt64($has, 16)) $shown $asked).GetEnumerator()) { $row[$one.Key] = $one.Value }
      }
      $is_through = $true
    } catch { if (-not $row.why) { $row.why = "$_" }; throw } finally {
      if (-not $is_through -and -not $row.why) { $row.why = $stopped }
      Record $row
    }
  }
  # Nobody gets here unless Pinyin typed Chinese again.
  $back, $then = $script:put_back, 'pinyin'
  if ($null -eq $delay) {
    Need (-not $has_program -or $row.asked -eq 0) "nobody pressed anything, and the program asked for a layout $($row.asked) times"
    Record @{ cell = $script:cell; step = 'without a key'; what = $way; places = $row.places; loaded = $row.loaded; asked = $row.asked; sources = $row.sources; put_back = $back; then = $then }
    $without_key[$way] = $row.sources
    return "$($row.sources.Count) values about the input sources without a key, $($back.Count) once Pinyin is back; then $then"
  }
  $row.step, $row.put_back, $row.then = 'result', $back, $then
  $row.typed = "after $($row.at) ms, $(if ($row.was_loaded) { 'still loaded' } else { 'unloaded' }): '$($row.at_once)' ($($row.layout)), then $then"
  if ($has_program) {
    # When the keys really went out, and not when they should have.
    $late = ((Read-Time $row.pressed) - (Read-Time $row.moment)).TotalMilliseconds + $row.sent[0] - $delay
    $is_on_time = $late -ge -1 -and $late -lt 30 -and [Math]::Abs($row.sent[2] - $row.sent[1] - $gap) -lt 10
    $is_same = $is_on_time -and -not $row.changed
    $row.right, $row.unclear = ($row.right -and $is_same), ($row.unclear -and $is_same)
    $row.typed += "; $(if ($row.right) { 'right' } elseif ($row.unclear) { 'letters were lost, so nobody can tell' } else { 'WRONG' })"
  }
  Keep-Row $row
  $row.typed
}

function Measure-Unloaded {
  $script:caller, $script:writer, $script:program, $script:rows, $script:document, $script:is_owed, $script:is_broken = $null, $null, '', @(), $null, $false, $false
  $script:folder = "$PWD\product"
  $changes.exchanged = '$tips = ($list | Where-Object LanguageTag -like ''zh-Hans*'').InputMethodTips; $tips.Clear(); $tips.Add(''' + $tips.wubi + ''')'
  $way = $Part -replace '^unloaded-'
  $has_program = $way -in 'program', 'exchanged'
  Measure-It 'the program that opens the others' { $script:program = Build-Caller; 'built' }
  Keep-Entry
  Open-Other
  try {
    Begin-Entry
    if ($has_program) {
      Measure-It 'the program starts' { "process $(Start-Product), $((Get-FileHash "$script:folder\winime.exe").Hash.ToLower())" }
      $script:way = $way
      Measure-It "$way, no key" { Try-Unloaded $way }
      # Nothing to compare the others with.
      if (-not $without_key[$way]) { $script:is_broken = $true }
    }
    # Once it is broken whatever follows would say nothing about its own time. After a try that was not measured, whatever the
    # reason, nothing is changed or pressed any more either. A try that nobody can judge is made again after the others, with the
    # same delay, but no more than fifteen are made.
    $delays = [Collections.Generic.List[int]] $(if ($way -eq 'late') { @(3000) * 12 } else { @(0, 60, 90, 120, 150, 200) * 2 })
    for ($round = 1; $round -le $delays.Count -and -not $script:is_broken; $round++) {
      $script:way, $lost = $way, $script:failed
      Measure-It "$way, $round" { Try-Unloaded $way $delays[$round - 1] }
      if ($script:failed -ne $lost) { break }
      if ($script:rows[-1].unclear -and $delays.Count -lt 15) { $delays.Add($delays[$round - 1]) }
    }
    Measure-It 'twelve that can be judged' { $told = @($script:rows | Where-Object { -not $_.unclear }).Count; Need ($told -eq 12) "there are $told of them after $($script:rows.Count) tries"; "after $($script:rows.Count) tries" }
    if ($has_program) { Measure-It 'the program ends' { Stop-Product } }
  } finally {
    Get-Process winime -ErrorAction Ignore | Stop-Process -Force
    Copy-Item $log_file "$Out/log.txt" -ErrorAction Ignore
    Measure-It 'the input sources after all that' { See-As-Before "$Out/after.json" }
    Measure-It 'the source and the mode from the beginning' { Restore-Entry }
    Close-Other
    if ($script:caller) { $script:caller.StandardInput.WriteLine('quit') }
  }
  $script:rows | Group-Object way, was_loaded, at_once, layout, then -CaseSensitive | ForEach-Object { "$($_.Count) x $($_.Name)" }
  if ($has_program) {
    $unclear = @($script:rows | Where-Object unclear).Count
    $wrong = @($script:rows | Where-Object { -not $_.right -and -not $_.unclear })
    $script:failed += $wrong.Count
    "WRONG in all: $($wrong.Count) of $($script:rows.Count - $unclear); letters were lost in $unclear more"
  }
}

# ---- swallowed

# The keys, whether the hook in front of the one of the program keeps K, whether the mouse moves, how often on every machine,
# and what has to be typed afterwards. Where that is not said, it is only counted.
$swallowed_ways = [ordered]@{
  'K let through, Ctrl and K' = 'Ctrl and C', $false, $false, 5, 'us'
  'K let through, Ctrl let go before K' = 'Ctrl let go before C', $false, $false, 5, 'us'
  'K kept, Ctrl and K' = 'Ctrl and C', $true, $false, 15, 'us'
  'K kept, Ctrl let go before K' = 'Ctrl let go before C', $true, $false, 15, 'us'
  'K kept while the mouse moves, Ctrl and K' = 'Ctrl and C', $true, $true, 15, $null
  'K kept while the mouse moves, Ctrl let go before K' = 'Ctrl let go before C', $true, $true, 15, $null
  'a tap' = 'tap', $false, $false, 30, 'pinyin'
  'a tap while the mouse moves' = 'tap', $false, $true, 30, 'pinyin'
  'a tap, Ctrl is repeated' = 'long tap', $false, $false, 5, 'pinyin'
}
$held_for = 40, 80, 160, 320, 500

# What the program says of the keys it saw, of its looks for others, of how often it found one, and of how often it asked a
# window for a layout.
function See-Program {
  $said = (Ask-Program status).text
  $sees = [ordered]@{}
  foreach ($one in @('keys', '(\d+) keys seen'), @('looks', '(\d+) looks while Ctrl was down'), @('found', '(\d+) times Ctrl did not count'), @('asked', 'asked for a layout (\d+) times')) {
    if ($said -notmatch $one[1]) { throw "it does not say '$($one[1])'" }
    $sees[$one[0]] = [int] $Matches[1]
  }
  [pscustomobject] $sees
}

# One of those ways, typed from the US keyboard, so Chinese says that it switched.
function Try-Swallowed($what, $number) {
  $order, $keeps, $moves, $null, $wanted = $what
  $app = $script:watched = $script:elsewhere
  $null = Bring $app 'to begin with'
  Begin-With $app us
  $before = Read-App $app
  $steps = Get-Script ($order -replace '^long ') right 80 | ForEach-Object { , ($_[0], $(if ($_[1][0] -eq 0x43) { 0x4b, 0x25, $_[1][2] } else { $_[1] })) }
  $hold = switch ($order) { 'tap' { $held_for[$number % $held_for.Count] } 'long tap' { 600 } }
  if ($hold) {
    $first, $rest = $steps
    $steps = @(, $first) + @(if ($order -eq 'long tap') { 500, 533, 566 | ForEach-Object { , ($_, $first[1]) } }) + @($rest | ForEach-Object { , (($_[0] - 60 + $hold), $_[1]) })
  }
  $has_program = $null -ne (Get-Process winime -ErrorAction Ignore)
  $saw = if ($has_program) { See-Program }
  Need-Front $app 'the keys'
  [Lab.Kept]::Keep($keeps)
  [Lab.Unseen]::Move($moves)
  try {
    if ($moves) { Pause-For 50 }
    Play $steps
  } finally { [Lab.Unseen]::Move($false) }
  $typed = Type-Keys $app @() $before { $args[0] -cin $types_as.us, $types_as.pinyin }
  $has = '0x{0:x8}' -f [Lab.Native]::LayoutOf($app.top)
  $row = [ordered]@{
    cell = $script:cell; step = 'result'; program = 'lab'; way = $script:way; typed = $typed; layout = $has; switched = $typed -ceq $types_as.pinyin
    hooked = [Lab.Kept]::Hooked; swallowed = [Lab.Kept]::Swallowed; raw = [Lab.Kept]::Raw; raw_others = [Lab.Kept]::RawOthers; held_for = $hold
    moved = $(if ($moves) { [Lab.Unseen]::Moved } else { 0 }); steps = $steps.Count; sent = [Lab.Product]::Sent
  }
  # What is known by now is written down also when the program does not answer any more. Then it is no result.
  $sees = if ($has_program) { try { See-Program } catch { $row.step, $row.why = 'try', "$_"; Record $row; throw } }
  if ($has_program) { $row += [ordered]@{ program_saw = $sees.keys - $saw.keys; looked = $sees.looks - $saw.looks; found = $sees.found - $saw.found; looks = $sees.looks; asked = $sees.asked - $saw.asked } }
  Keep-Row $row
  Need ($typed -cin $(if ($wanted) { $types_as[$wanted] } else { $types_as.us, $types_as.pinyin })) "it typed '$typed' ($has), found $($row.found)"
  if ($has_program) { Need ($row.asked -eq [int] $row.switched) "it typed '$typed', and the program asked for a layout $($row.asked) times" }
  "'$typed' ($has); the program saw $($row.program_saw) of $($row.steps), looked $($row.looked) times and found $($row.found); the hook in front had K $($row.hooked) times and kept $($row.swallowed); the mouse moved $($row.moved) times"
}

# It may only look while Ctrl is down.
function Try-Looks {
  $app = $script:watched = $script:elsewhere
  $null = Bring $app 'the looks'
  Need-Front $app 'the looks'
  $looks = @((See-Program).looks)
  Pause-For 2000
  $looks += (See-Program).looks
  Play ((0, (0xa3, 0x1d, 1)), (600, (0xa3, 0x1d, 3)))
  Pause-For 200
  $looks += (See-Program).looks
  Pause-For 2000
  $looks += (See-Program).looks
  Record @{ cell = $script:cell; step = 'looks'; looks = $looks }
  Need ($looks[0] -eq $looks[1] -and $looks[2] -eq $looks[3]) "it looks while no Ctrl key is down: $looks"
  Need ($looks[2] - $looks[1] -ge 10) "it looked only $($looks[2] - $looks[1]) times in 600 ms with Ctrl down"
  "$($looks[2] - $looks[1]) looks in 600 ms with Ctrl down, none in 2 s before and after it"
}

# K alone. What changes for a program that has no hook, or whose hook is behind?
function Try-Alone($keeps) {
  $app = $script:watched = $script:elsewhere
  $null = Bring $app 'K alone'
  Need-Front $app 'K alone'
  $seen = Keys-Seen
  [Lab.Kept]::Keep($keeps)
  $later = $down = 0
  for ($n = 0; $n -lt 20; $n++) {
    $last = [Lab.Kept]::LastTime()
    Pause-For 60
    Play (, (0, (0x4b, 0x25, 0)))
    Pause-For 20
    if ([Lab.Kept]::IsDown()) { $down++ }
    if ([Lab.Kept]::LastTime() -ne $last) { $later++ }
    Play (, (0, (0x4b, 0x25, 2)))
    Pause-For 20
  }
  Pause-For 2500
  $now = Keys-Seen
  $row = [ordered]@{
    cell = $script:cell; step = 'alone'; keeps = $keeps; pressed = 20; hooked = [Lab.Kept]::Hooked; swallowed = [Lab.Kept]::Swallowed; raw = [Lab.Kept]::Raw
    last_input_changed = $later; down = $down; program_saw = $now - $seen
  }
  Record $row
  "20 times down and up: the hook in front had $($row.hooked) and kept $($row.swallowed), the window without a hook $($row.raw), the program $($row.program_saw); the time of the last input changed $later times, Windows called K down $down times"
}

# What a program that does not get the letter could still find out: the order of the keys, whether the press and whether the
# release of the letter is kept, and whether the mouse moves meanwhile. The last two are the taps it must not be wrong about.
$unseen_cases = [ordered]@{
  'both kept, K up first' = 'Ctrl and C', $true, $true, $false
  'both kept, Ctrl up first' = 'Ctrl let go before C', $true, $true, $false
  'only the press kept' = 'Ctrl and C', $true, $false, $false
  'only the release kept' = 'Ctrl and C', $false, $true, $false
  'nothing kept' = 'Ctrl and C', $false, $false, $false
  'a tap' = 'tap', $false, $false, $false
  'a tap while the mouse moves' = 'tap', $false, $false, $true
}
function Try-Unseen($case) {
  $order, $presses, $releases, $moves = $unseen_cases[$case]
  $steps = Get-Script $order right -1 | ForEach-Object { , ($_[0], $(if ($_[1][0] -eq 0x43) { 0x4b, 0x25, $_[1][2] } else { $_[1] })) }
  Need-Front $script:elsewhere 'the keys'
  [Lab.Kept]::Keep($presses, $releases)
  [Lab.Unseen]::Start($moves)
  try {
    Pause-For 50
    Play $steps
    Pause-For 100
  } finally {
    $seen = [Lab.Unseen]::Stop()
    $others = [Lab.Unseen]::Others
    [Lab.Kept]::Keep($false)
    # Without a release that Windows gets the letter would stay down for every program.
    if ($releases) { Play (, (0, (0x4b, 0x25, 2))) $anywhere; Pause-For 50 }
  }
  $stays = [Lab.Kept]::IsDown()
  Record ([ordered]@{
    cell = $script:cell; step = 'unseen'; case = $case; rows = $seen; readings = [Lab.Unseen]::Readings
    longest_ms = [Math]::Round([Lab.Unseen]::Longest, 1); others = $others; letter_stays_down = $stays
  })
  Need ($others -eq 0) "something else was pressed or moved $others times"
  Need (-not $stays) 'K stays down'
  "$(@($seen | Where-Object { $_[1] -like 'seen: *' }).Count) movements seen, $(@($seen | Where-Object { $_[1] -like 'kept: *' }).Count) kept; $([Lab.Unseen]::Readings) looks, at most $([Math]::Round([Lab.Unseen]::Longest, 1)) ms apart"
}
# Without the program, so that nothing answers to the taps. What the numbers say is counted from the rows and not here.
function Measure-Unseen {
  $lost = $script:failed
  try {
    Measure-It 'a look from behind another hook' { [Lab.Unseen]::Begin(0xa3, 0x4b); [Lab.Kept]::Begin(0x4b); 'the hook that keeps K is called first' }
    foreach ($case in $unseen_cases.Keys) {
      if ($script:failed -eq $lost) { Measure-It "unseen, $case, to begin with" { $null = Bring $script:elsewhere 'to begin with'; Begin-With $script:elsewhere us; 'in front, with the US keyboard' } }
      for ($round = 1; $round -le 30 -and $script:failed -eq $lost; $round++) { Measure-It "unseen, $case, $round" { Try-Unseen $case } }
    }
  } finally {
    [Lab.Kept]::End()
    [Lab.Unseen]::End()
  }
}

function Measure-Swallowed {
  $script:caller, $script:writer, $script:program, $script:rows, $script:document = $null, $null, '', @(), $null
  $script:folder = "$PWD\product"
  Measure-It 'the program that opens the others' { $script:program = Build-Caller; 'built' }
  Keep-Entry
  Open-Other
  try {
    Begin-Entry
    Measure-Unseen
    Measure-It 'the program starts' { "process $(Start-Product), $((Get-FileHash "$script:folder\winime.exe").Hash.ToLower())" }
    Measure-It 'another hook in front of it' { [Lab.Kept]::Begin(0x4b); 'installed after it' }
    foreach ($keeps in $false, $true) { Measure-It "K alone, $(if ($keeps) { 'kept' } else { 'let through' })" { Try-Alone $keeps } }
    # The one that is installed last is called first, and the program may have installed its own again meanwhile.
    $installed = { (Ask-Program status).text -match 'hook: installed, (\d+) times' | Out-Null; $Matches[1] }
    Measure-It 'how often its hook was installed' { & $installed }
    Measure-It 'the other hook in front again' { [Lab.Kept]::End(); [Lab.Kept]::Begin(0x4b); 'installed after it' }
    Measure-It 'when it looks, to begin with' { Try-Looks }
    # Mixed, so that a tap also comes right after a letter that was kept.
    for ($round = 1; $round -le 30; $round++) {
      foreach ($way in $swallowed_ways.Keys) {
        $number = $round * $swallowed_ways[$way][3] / 30
        $script:way = $way
        if ($number -eq [Math]::Floor($number)) { Measure-It "$way, $number" { Try-Swallowed $swallowed_ways[$way] $number } }
      }
    }
    Measure-It 'when it looks, by the end' { Try-Looks }
    Measure-It 'how often its hook was installed by the end' { & $installed }
    Measure-It 'the program ends' { Stop-Product }
    for ($round = 1; $round -le 5; $round++) { $script:way = 'without the program, K kept'; Measure-It "$script:way, $round" { Try-Swallowed $swallowed_ways['K kept, Ctrl and K'] $round } }
  } finally {
    if ([Lab.Kept]::Hooked -ne $null) { try { [Lab.Kept]::End() } catch { "$_" } }
    Get-Process winime -ErrorAction Ignore | Stop-Process -Force
    Copy-Item $log_file "$Out/log.txt" -ErrorAction Ignore
    Measure-It 'the source and the mode from the beginning' { Restore-Entry }
    Close-Other
    if ($script:caller) { $script:caller.StandardInput.WriteLine('quit') }
  }
  $script:rows | Group-Object way, typed -CaseSensitive | ForEach-Object { "$($_.Count) x $($_.Name)" }
}

# ---- all of them

$gap_ways = @{
  gone = 'Pinyin last, Wubi goes', 'Wubi last, Wubi goes', 'Wubi last and still active, Wubi goes', 'exchanged and back', 'exchanged, Wubi used, and back', 'exchanged, messages all the while, and back'
  same = 'us, last pinyin', 'us, last wubi', 'on, last pinyin', 'on, last wubi', 'us, last pinyin, wubi elsewhere', 'us, last wubi, pinyin elsewhere',
    'new, last pinyin', 'new, last wubi'
  each = 'in front, to pinyin', 'in front, to us', 'behind, to pinyin', 'behind, to us'
  cut = 'nothing', 'left Ctrl', 'message to us; rest', 'message to us', 'left Ctrl, message to us', 'Win and Space; rest', 'message to pinyin', 'right Ctrl, message to pinyin'
  english = 'new', 'left in Chinese', 'left in English'
  back = 'left in Chinese', 'left in English'
}
$flicker_often = @('Chinese; nihao_; 80; Ctrl', 'Chinese; nihao_; 80; nothing', 'Chinese; nihao_; 30; Ctrl', 'Chinese; nihao_; 30; nothing', 'Chinese; nihao; 80; Ctrl') * 3
$flicker_seldom = @('English; nihao_; 80; Ctrl', 'English; nihao_; 30; Ctrl') * 3

# Every way once in every round. A round has a document of its own, and so has whatever follows a try that failed.
function Measure-Ways($name, $ways, $count, $try, $label) {
  $script:host_name, $script:unopened = $name, 0
  try {
    for ($round = 1; $round -le $count; $round++) {
      $script:mode_now = $null
      foreach ($what in $ways) {
        $lost, $script:way = $script:failed, "$label$what"
        # What is about a new document opens it itself, after whatever has to be done before.
        $is_new = $what -like 'new*'
        if ($is_new -and $script:document) { Close-Any $script:document; $script:document = $null }
        if (-not $script:document -and -not ($is_new -and $Part -eq 'same')) {
          Measure-It "$name, a document" { $script:document = Open-Any $name; First-Key $script:document; 'opened' }
        }
        if ($script:failed -eq $lost) { Measure-It "$name, $label$what, $round" { & $try $script:document $what } }
        if ($script:failed -ne $lost -and $script:document) { Close-Any $script:document; $script:document = $null; $script:mode_now = $null }
      }
      if ($script:document) { Close-Any $script:document; $script:document = $null }
    }
  } finally {
    if ($script:document) { Close-Any $script:document; $script:document = $null }
  }
}

function Say-Ways {
  $script:rows | Group-Object program, way -CaseSensitive | ForEach-Object {
    $one = $_.Group[0]
    $kinds = if ($Part -eq 'each') { { "in front $($_.in_front.typed), the other $($_.other.typed), this one again $($_.this.typed)" } } else { { "'$($_.typed)'" } }
    $found = ($_.Group | Group-Object $kinds -CaseSensitive | ForEach-Object { "$($_.Count) x $($_.Name)" }) -join ', '
    '{0,-60} {1}' -f "$($one.program), $($one.way), in all", $found
  }
}

function Measure-Gaps {
  $script:caller, $script:writer, $script:program, $script:rows, $script:document = $null, $null, '', @(), $null
  $hosts = 'lab', 'notepad', 'chromium', 'vscode', 'terminal'
  Measure-It 'the program that opens the others' { $script:program = Build-Caller; 'built' }
  Open-Other
  try {
    switch ($Part) {
      'same' {
        foreach ($order in @('pinyin', 'wubi'), @('wubi', 'pinyin')) {
          $lost = $script:failed
          Measure-It "$($order -join ' before ')" {
            $said = Set-Tips $order
            # One that was just added can take a while.
            for ($n = 1; $true; $n++) { try { $gives = Learn-Tips; break } catch { if ($n -eq 6) { throw }; Record @{ cell = $script:cell; step = 'not yet'; why = "$_" }; Pause-For 5000 } }
            "$gives; the list has now: $said"
          }
          if ($script:failed -ne $lost) { continue }
          $first = $order[0] -eq 'pinyin'
          foreach ($name in $hosts) {
            Measure-Ways $name $(if ($first) { $gap_ways.same } else { $gap_ways.same | Where-Object { $_ -notlike '*elsewhere' } }) $(if ($first) { 3 } else { 2 }) ${function:Try-Same} "$($order[0]) first: "
          }
        }
      }
      'each' {
        try {
          foreach ($on in $false, $true) {
            $lost = $script:failed
            Measure-It "an input method for every window: $on" {
              # The documented command first. What it leaves of the parameter of the system says whether the two are the same.
              $said = powershell -NoProfile -Command "Set-WinLanguageBarOption$(if ($on) { ' -UseLegacySwitchMode' }); (Get-WinLanguageBarOption).IsLegacySwitchMode"
              $after = [Lab.Gaps]::EachWindow()
              if ($after -ne $on) { [Lab.Gaps]::SetEachWindow($on) }
              $is = [Lab.Gaps]::EachWindow()
              if ($is -ne $on) { throw "the setting did not change: the command left $said and $after" }
              Close-Other
              Open-Other
              "the command says $said, the parameter was $after after it and is $is"
            }
            if ($script:failed -ne $lost) { continue }
            foreach ($name in $hosts) { Measure-Ways $name $gap_ways.each $(if ($on) { 4 } else { 2 }) ${function:Try-Each} "$(if ($on) { 'every window' } else { 'all windows' }): " }
          }
        } finally { [Lab.Gaps]::SetEachWindow($false) }
      }
      'gone' {
        Measure-It 'both of them' {
          $null = Set-Tips 'pinyin', 'wubi'
          for ($n = 1; $true; $n++) { try { return Learn-Tips } catch { if ($n -eq 6) { throw }; Pause-For 5000 } }
        }
        for ($round = 1; $round -le 3; $round++) {
          foreach ($way in $gap_ways.gone) { $script:way = $way; Measure-It "$way, $round" { Try-Gone $way } }
        }
      }
      'cut' { foreach ($name in $hosts) { Measure-Ways $name $gap_ways.cut $Rounds ${function:Try-Cut} } }
      'flicker' {
        foreach ($name in $hosts) {
          $often = $name -eq 'notepad'
          Measure-Ways $name $(if ($often) { $flicker_often + $flicker_seldom } else { ($flicker_often + $flicker_seldom) | Select-Object -Unique }) $(if ($often) { 10 } else { 2 }) ${function:Try-Flicker}
        }
      }
      'english' {
        $lost = $script:failed
        Measure-It 'Pinyin begins in English' { Make-English }
        if ($script:failed -eq $lost) { foreach ($name in $hosts) { Measure-Ways $name $gap_ways.english $Rounds ${function:Try-English} } }
      }
      'back' {
        $lost = $script:failed
        Measure-It 'the program that writes' {
          $script:writer = Start-Caller $script:program
          $level = Tell $script:writer level
          if ($level -ne '0x00002000') { throw "it runs at level $level" }
          'started'
        }
        foreach ($mode in 'Chinese', 'English') {
          if ($mode -eq 'English') { Measure-It 'Pinyin begins in English' { Make-English } }
          if ($script:failed -ne $lost) { break }
          # Where Pinyin begins in Chinese it never comes back in English, so there the writing of Chinese needs a Shift.
          $ways = $gap_ways.back + $(if ($mode -eq 'Chinese') { 'Chinese, after Shift' } else { 'left in Chinese, not written' })
          foreach ($name in $hosts | Where-Object { $_ -ne 'lab' }) { Measure-Ways $name $ways (2 * $Rounds) ${function:Try-Back} "$mode by default: " }
          $lost = $script:failed
        }
      }
    }
  } finally {
    Measure-It 'a keyboard layout at the end' { $null = Bring $script:elsewhere end; $null = Send-To $script:elsewhere us; 'selected' }
    Close-Other
    foreach ($program in $script:caller, $script:writer) { if ($program) { $program.StandardInput.WriteLine('quit') } }
  }
  Say-Ways
}
