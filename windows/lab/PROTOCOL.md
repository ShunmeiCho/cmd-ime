# Measuring protocol

**Question.** On Windows, does a program that switches the input source ever get "success" back while
the keys typed next still produce the previous language?

This file fixes the answer's rules before any data exists. The block at the end is what the tool
reads. [DESIGN.md](DESIGN.md) says how each reading is made and what it rests on.

Raw files and the block use the Chinese values of the project's acceptance check. This file
introduces each of them once, next to its English name.

## Versions

Every start and end line names the version it was made under, and `lab report` never adds up
attempts of two versions. A change to this file gets a new `version` and says in `changes` what
changed. A version that attempts were made under stays in `earlier`, whole, so that they can still be
judged by their own rules. A version is committed before its first attempt.

Version 15 is the first one that data are collected under. They are collected in the cloud, on machines of a build
service, and [Which runs count](#which-runs-count) says which runs those are. The input sources below are the ones
such a machine has once their languages are added. The direction 同一语言的两个输入法 (two input methods of one
language) is not in this version, so it says nothing about it.

The tool was rehearsed on such machines before. That showed how long text can take to arrive and what an editor
shows during a composition, and the rules for reading the text were changed for it. A later rehearsal made one of
691 attempts that produced no text, which left its cell with 29 attempts of the wide N and no way to a conclusion;
since version 4 such attempts are made up for, by a rule that does not ask which language came out. An upper bound
asked for all 100 attempts in the wide N, so one such attempt would have ruled it out for good; since version 6 it
asks for 90. Both changes came from attempts that showed no text at all. Versions 7 to 11 came from reviews of the
rules and the tool, not from a result. Version 12 waits 15 s for the text instead of 3 s, because in four self tests of
Visual Studio Code the right text was in the file only after 3.2 to about 9.5 seconds. Only an attempt whose text is
not there yet, or not committed yet, waits longer for it, whatever language it is in. Version 13 came from the review of
version 12, before anything was registered. It closed ways in which more could have been concluded than was measured.
Version 14 changed only what the next paragraph says was known. Version 15 came from the second review, of version 14,
and closed more of them, all where the conclusions are drawn over several runs.

**What was known before.** Nothing typed in a rehearsal counts as data, but it was seen. Of 12,458 attempts of the
cells in the rehearsals before version 12 whose records were kept, none read 旧语言; nine gave no text or could not be
used, and all others read 正确. A separate job that is not part of the protocol had also tried path 乙 alone from an
input method to a layout: the call reported success, and the window did not switch. The cell `B-lab-zh-latin` is new
in version 12 because of that. No rule was chosen by which language came out; this one cell was. In the five
rehearsals under versions 12 to 14 all 150 attempts of that cell read 旧语言, and all 3,450 attempts of the other 23
cells read 正确. So before the first run that counts, 旧语言 is expected in that cell and in no other. That changed no
rule and no cell.

## Cells

A cell is one combination of path, input sources, host, start state and delay.

| Path | What is called |
|---|---|
| 甲 message | `WM_INPUTLANGCHANGEREQUEST` posted to the window in front |
| 乙 profile | `ITfInputProcessorProfileMgr::ActivateProfile` |
| 丙 combined | the profile, then the message |

Two more paths are named here and not run by the tool: 对照 (control), the system's own switching keys,
and 产品 (product), a finished program that is triggered from outside. A self test uses 假切 (pretended:
success is claimed and nothing is switched) and 预切 (preset: the target was active beforehand).

- **Main cells** (`main`): the three paths in five hosts. They start after Latin typing, go from the US
  layout to Microsoft Pinyin, and wait 200 ms.
- **Factor cells** (`factors`): path 丙 in the tool's own window, with one thing changed at a time:
  the delay (0, 50, 200, 500 ms), the start state, or the direction. The main cell `C-lab` is the common
  step of all three series.
- **One more cell** (`extra`): `B-lab-zh-latin`, path 乙 in the tool's own window, from Microsoft Pinyin to the US
  layout. It belongs to no series. It differs from the factor cell `C-lab-zh-latin` in the path only.

| Host | Program |
|---|---|
| `lab` | the tool's own test window, in a process of its own |
| `notepad` | Notepad |
| `chromium` | Edge, or Chrome where Edge is missing |
| `vscode` | Visual Studio Code |
| `terminal` | Windows Terminal |

| Start state | How it is reached | What proves it |
|---|---|---|
| 刚打过拉丁字母 after typing | the source is selected and its baseline keys are typed | they produced exactly `baseline_text` |
| 没打过 fresh | the text field is replaced by a new one, then the source is selected | the state reads as the source's did in the self test |
| 输入法停在内部英文模式 English mode | the target is selected and `mode_key` pressed until its mode reads differently; then as in the first row | `baseline_text` |

The first name says "Latin letters" because that is what the main cells type. Where the source is
Chinese, its baseline is Chinese text.

## Probes

Both sides get the same keys. The last one commits.

| Pair | Keys | On the source | On the target | First key leaked |
|---|---|---|---|---|
| latin to zh | n i h a o space | `nihao ` | `你好` | `n`, then what i h a o space gives |
| zh to latin | n i h a o space | `你好` | `nihao ` | cannot be told apart, not reported |
| latin to ja | n i h o n g o enter | `nihongo` and a line end | `にほんご` | `nいほんご` |
| latin to ru | g h b d t n space | `ghbdtn ` | `привет ` | `gривет ` |

What the source gives includes the character of the commit key itself. Letters that are still being
composed lack it, so they never pass for the old language. What follows a leaked `n` in Chinese
depends on the input method's dictionary; the self test types it three times and takes the text when
all three agree. Before texts are compared, CR and CRLF become LF and a no-break space becomes a space.

## One attempt

1. The focus is checked and the start state is prepared.
2. The switch is made. Every return value is stored as it came.
3. `delay` passes, counted from the moment the last call returned. Then the state is read, the focus is
   checked and the first key pressed. That takes a few milliseconds, more in the hosts that are asked for
   their focused field, so the true gap is a little longer than `delay`; `calls` and `key_times` hold it.
4. The keys are injected as scan codes, one at a time, `key_gap_ms` apart. Each key goes down and up in
   one injection.
5. The text is read until it has settled and is committed, or until `settle.timeout_ms` after the commit
   key are over.
6. The state is read once more, the focus is checked, and anything left in composition is cancelled.

**Settled.** The document is read every `settle.poll_ms` after the commit key. The text has settled when the
last reads all agree, there are at least `settle.same_reads` of them, and the first and last of these lie at
least `settle.span_ms` apart. A failed read breaks the row. No text at all may still be on its way, so it
only counts as settled when the last read lies at least `settle.timeout_ms` after the commit key. Reading
also goes on while the host says that the text is still being composed. The first read that lies
`settle.timeout_ms` or more after the commit key is the last one, and it counts like the others. Whatever was
read after it does not count. All of this is reckoned from `submit_time`, by the tool and by the judgement.

**Committed.** What counts as proof depends on the host:

| Host | Proof that the text is no longer being composed |
|---|---|
| `lab` | the composition messages of the window have ended and its composition string is empty |
| `chromium` | the page's last composition event is `compositionend`, or there was none |
| `terminal` | the text was delivered to a console program, which only happens to committed text |
| `notepad`, `vscode` | they do not say. Once the text has settled, Enter is pressed once more. An open composition takes that key for itself, so the text is committed when the document then holds the same text and one line end after it, and nothing else. This has to be read within `settle.timeout_ms` of that key |

That Enter key is not part of the probe. When it was sent is stored in `enter_time`, how many of its two
events were injected in `enter_events`, and what the document held after it in `after_enter`. A key that was
sent before the last read of the text that counts, or not injected whole, proves nothing, neither here nor in
the self test.
Where there is no text, or it did not settle, nothing counts as committed, whatever the host says.

**Focus.** Before every key, at the start, at the end, and every 10 ms while waiting, four things have to be
those of the test document: the window in front, the focused control, the document it shows, and, in every
host but `lab`, whose window has one field only, the focused field inside the window. Nobody may be at the
machine, neither before such a check nor after it. A read that finds another field in focus, or another
document in the window, is a failed check as well, even when the next one finds everything in its place
again. So is a `focus_lost` in `composition`: the window of `lab` notes by itself when its field loses the
focus, however short that was. What it noted before the tool brings it to the front is dropped, though, also when
the tool did not cause it. The other hosts note nothing, and a focus that leaves them between two checks and is
back for the next one is not seen. A check lets one key through at most. What changes only after the check has
begun may still send that one key elsewhere; [DESIGN.md](DESIGN.md) says on which conditions that would be accepted.

## Judging an attempt

Three columns, each with exactly one value. The first row that applies wins. A field that cannot be read
hides nothing that another one says: one failed focus check makes the attempt 无效 whatever is missing
beside it.

| Text (`typing`) | When |
|---|---|
| 无效 invalid | a focus check failed, or the test window noted that it lost the focus; the baseline failed; the desktop was not interactive; the target ran with more rights than the tool; or fewer events were injected than asked for |
| 判不了 undecided | a raw field is missing or does not fit the attempt: other scan codes than those of the probe, more events than asked for, or not one return value for every call of the path; the text could not be read or did not settle; or there is text whose commitment is not confirmed |
| 旧语言 old | exactly the source's text |
| 正确 correct | exactly the target's text |
| 首键漏出 first key leaked | the source's first letter, then what the other keys give on the target |
| 没出字 nothing | the read succeeded and there was no text until the time was up |
| 别的文字 other | anything else, a mixture of both included |

| Call (`call`) | When |
|---|---|
| 没有调用 none | path 对照; or path 产品 when nothing was triggered |
| 成功 success | 甲: the message was posted (not 0). 乙: exactly `S_OK`, 0. 丙: both. 产品: it reports success (not 0) |
| 被拒 rejected | everything else, `S_FALSE` included |

The baseline failed when its text is not `baseline_text`, and for 没打过 when a reading that its source has
says something else than in the self test, or 读不到. A reading that is not there at all is a missing raw
field.

| State before typing (`pre_state`) | When |
|---|---|
| 不是目标 not the target | at least one reading differs from the target's value |
| 读不全 incomplete | at least one reading is missing |
| 是目标 the target | everything else |

A layout has one reading, `hkl`, the HKL of the target thread. An input method has three: `hkl`, `tsf` (its
profile) and `mode` (its internal mode). The target's values are those the self test read while the target
was typing its own language. One that differed between those attempts counts as missing, and so does `mode`
unless it moved in all three attempts for which the input method was put into its internal English mode.
Outside the own window the tool reads only `hkl`, so an input method's state there is 不是目标 or 读不全, never 是目标.

A state that is not the target is one of three (`off_target`). 内部英文模式 (internal English mode): of the
readings only `mode` differs. 旧的 (still the old one): every one of `hkl` and `tsf` that differs is the
source's. 第三种 (a third one): the rest.

## Numbers of a cell

- **Started** = the seven text results + interrupted (no end line) + bad lines. A report whose sums
  differ is refused.
- **Decidable** = all text results except 无效 and 判不了.
- **Wide N** = decidable, call 成功, and text 旧语言, 正确 or 首键漏出.
- **Strict N** = the part of the wide N whose state was 是目标.
- **Silent failures**, wide or strict = the attempts of that N whose text is 旧语言.
- Wide failures are also split by state, and those whose `hkl` already was the target's are counted.
- 首键漏出, 没出字 and 别的文字 are reported on their own and never as failures.

**Conclusion.** One for wide and one for strict. The first line that applies wins.

1. 测到了 (observed): at least one failure, whatever N is.
2. 测不了 (cannot be measured), with the first reason that applies:
   - `no_data`: nothing was started.
   - `too_many_lost`: interrupted, bad, 无效, 判不了, 没出字 and 别的文字 together exceed a fifth of the
     started attempts.
   - `读不全`, strict only: a wide failure has an incomplete state; or the strict N is below 30 and any
     attempt of the wide N has one.
   - `n_below_30`: N is below 30.
3. 没测到，N 次 (not observed in N attempts): everything else.

A 测不了 is written with its reason, as in `测不了，n_below_30`.

**Longest row.** The most failures one after another among the attempts of that N, in order of time.
Attempts outside that N do not interrupt a row, and neither does the end of a batch.

**Clusters.** The exact runs test (Wald and Wolfowitz) on the same order: of all orders of the same
failures and passes, the share that has as few blocks as this one or fewer. At 5% or less the failures
are called clustered. With fewer than two failures, or no pass, nothing is said. One in twenty cells
without any pattern will look clustered, so the report also says how many
cells were tested (`wide_clusters_tested`, `strict_clusters_tested`).

**Upper bound.** For a conclusion of 没测到, and only then, a one-sided 95% bound on the failure rate is
given, 1 - 0.05^(1/N), rounded up. It needs an N of `bound.min_n` with `bound.per_boot` attempts in each
of `bound.min_boots` boots, and it says that it assumes independent attempts. Failures that come in
blocks break that assumption, so the bound is the best case and not a promise.

## How many attempts

1. Every cell gets attempts until `n` of them belong to the wide N, but no more than `n` and a quarter
   decidable ones (38 for 30). So a single attempt without text does not leave a cell without a
   conclusion. A cell that lacks some even then loses too many or is refused, and is concluded as it is.
   Whether the language was right plays no part in it.
2. **Not done in this version.** It takes a second start of the same machine, and a machine in the cloud is gone after
   its run. So `expand.hosts` is empty, no batch is started with `--expand`, and no upper bound is given: that needs
   two boots as well. The report names what a main cell with a failure lacks for it. The rule itself is:
   main cells with a wide failure, and those of the hosts in `expand.hosts`, go on to `expand.n`, from
   `expand.min_boots` boots with `expand.per_boot` each. If the owner of the machine says no to a
   restart, the answer is written down and one boot has to do. Two boot times less than two minutes
   apart are the same boot. A boot gets its `expand.per_boot` even when the boots before it already hold
   most of `expand.n`: after 70 and 20 attempts a third boot adds 30, which makes 120. The tool says how
   many it will add before it begins, and names the cells that this boot cannot finish: they need another
   boot, or the rest of their first round. While there are any it ends with exit code 1.

Cells take turns, `block` attempts each, and every second round runs backwards, so that a slow change of
the machine does not land on one cell. No cell ends early because of what it shows.

**Stopping.**

- A check finds that the focus has left the test document: nothing is typed after that, the attempt is recorded
  as 无效, and the batch ends. It also ends when an application cannot be brought to the front between two
  attempts.
- A key or the mouse is used by a person: the same, and the attempt stays without an end line.
- The tool injects one thing besides keys, a mouse event that moves nothing, to bring a test window to the front.
  Before each of them it looks whether somebody is at the machine. After a batch that ended because of the focus, a
  person or a fault of the tool, none follows, also not to put the input source back. After any other end, with
  its time up or cells left short as well, up to eight may follow for that, and so they may in `lab restore`.
- This version does not keep all of that in every case. A focus that was lost may be dropped unseen or fetched back
  before a self test or right after an application was opened, `lab restore` does not notice who comes in its first
  second, and a test window that does not answer can keep the input source from being put back.
  [DESIGN.md](DESIGN.md#what-is-not-repaired) lists every case. So this version runs only on a machine in the
  cloud that nobody uses.
- `stop_after_bad` attempts of one cell in a row are 无效 or 判不了: that cell is given up under this
  version. An interrupted attempt or a bad line starts the count again.
- One batch starts at most twice the missing attempts plus `stop_after_bad` per cell. It starts none after 55
  minutes, so that it is over, with the input source put back, within the hour.
- A cell whose host is missing, or whose host and pair passed no self test, is not run. Its conclusion is
  测不了, and the reason is stored. A batch that skips or gives up a cell ends with exit code 1, also when
  its time was up.

## Which runs count

The data come from the job `measure` in [windows.yml](../../.github/workflows/windows.yml) and from nothing else: not
from a rehearsal, not from a run of an earlier version, and not from anything typed before the registration.

**Registration.** This version, the parts of DESIGN.md it rests on and the steps of that job are reviewed first. Then
the number of the commit that holds them is written into a dated letter, which is kept with the raw data, and only then
the first run is started. Every run that counts uses this commit. Whoever changes the protocol, the tool or the steps
of the job after that makes a new version, which is registered again and begins with its first run.

**Start.** A run that counts is started by hand as `measurement`, with its number and the registered commit. It
refuses to begin on another commit, with a number that is not the next one, and as a re-run of an earlier run. The
next one is one more than the runs of that commit that began before it, and three is the last. Its title, its log
and its file `run.json` say what it is. It lists the measurements that were started before it, with whether the step
`Begin` of each was reached, and does not begin while one of them has not ended, or when an input source of the
protocol is still not enabled two minutes after it was added.
The same job can be started as `rehearsal of the measurement`; all three say that then, and it counts as little as
every other rehearsal.

**How many.**

- The first run counts, whatever comes out.
- A cell is concluded once its wide conclusion over the runs that count is 测到了 or 没测到, after what the archive takes
  away. As long as a cell is not, the next run follows after the end of the one before, up to three altogether. It
  measures all cells, not only those. Nobody chooses here: `conclude` names the next run, or says that there is none.
- Once every cell is concluded there is no further run. If one was started all the same, nothing is concluded from any
  of them. There is none either after a focus test that failed.
- A run counts from the line `MEASURING BEGINS` in its log, which comes right before the first command that types.
  From there it counts however it ends, also when it is cancelled or its time is up, and its archive is kept then
  too. If the archive of a run that began is lost all the same, the run keeps its number and nothing stands in for
  it. Nobody knows how its focus tests ended, so nothing is concluded from the other runs either. A run that did not
  get there, because the build failed, the machine did not start or a download failed, takes none of the three
  numbers. It is listed like the others, and its archive, if there is one, is not asked for.

**Every run stands for itself.** Each is on a new machine, with a self test, attempts and a report of its own, and
attempts of two runs are never added up. The conclusion of a cell over all runs is drawn once for wide and once for
strict, from the runs in which it has one:

1. 测到了, when at least one run says so.
2. 没测到, when none says 测到了 and at least one says 没测到, except as said below. It is not so for strict when a run
   says 测到了 for wide and has no conclusion for strict: the old language came out there, and it is not known whether
   the state said otherwise. In the report the number of attempts in each run and the number of runs stand beside
   it.
3. 测不了, when no run has a conclusion, with the reason of every run.

One thing reaches across runs. All of them build the tool from the same source, so a focus test that fails in one of
them takes away what every one of them measured, before and after it. When the self test of a host did not come to
an end of its own, a failure may have been lost with it, so that counts as one: it was killed, or it ended with a
code that is none of the tool, or what it found was not kept. A focus test that broke off by itself is no failure:
it says that nothing was tested, and that host is not measured in that run. But a run in which not one focus test
came to a result keeps no file of them. It cannot be told from one that lost the file, and counts as a failure too.

Whoever ends up with nothing that way, or with a run too many, writes a new version and registers it. The runs of the old
one stay listed, with their numbers.

All runs and all their numbers are listed, also those of a run that did not pass its self test or added nothing.

**Inside a run** the order is fixed:

1. The machine is looked at, once its input methods are ready, and once more at the end.
2. The self test, one host after the other: `lab`, `notepad`, `chromium`, `vscode`, `terminal`. Each is tested once. A host
   or pair that does not pass is not tested again in this run, and its cells are not measured in it.
3. Up to three batches of all cells. The second and the third go on where the one before stopped, and add nothing where
   nothing is missing. No attempt is taken out for it.
4. When something broke off and left the input state to be put back, `lab restore` does that before the next command, and
   `rescued.jsonl` says so.

**What the archive may take away.** The program [conclude](conclude/main.rs) draws the conclusions from the archives
of the runs. It is built with the tool and judges every attempt again from its raw fields by the tool's own rules.
What comes out has to be, byte for byte, the report that the run kept. It is given the archive of every run that
began. It concludes nothing when one of them is missing before another or is the one of a re-run, when the runs are
not of the registered commit or not in the order in which they were started, or when a self test is of another
machine or exe. A run after the last one that it is given is not noticed; the public list of runs shows it, and the
report says when it was looked at. Then it starts from the conclusions of that report and can turn one into 测不了 with
its reason, never the other way round. The report on the measurement uses what it says. It knows three reasons, and
all three hold for wide and for strict:

1. *Letters that wait for the commit key were not told apart the usual way.* The self test lets two ways pass,
   one of which can be text that is late. So the way of each host is fixed here, by the 330 attempts of 19 earlier
   self tests, which all went it: `lab`, `notepad` and `terminal` 没出字, because what they give back never holds the
   composition; `chromium` 判不了, because the page says that it composes, and not because it could not be asked;
   `vscode` 判不了 after an Enter key that began no line. When one of the three attempts of a pair goes another way,
   all cells of that host are 测不了 in this run. So they are in a host of the first kind when text of its groups
   `unswitched` and `preset` came to stay later than half of `settle.timeout_ms` once, or not at all after the keys
   were sent, with whichever pair. No text says nothing there.
2. *A key of the attempt before may have been counted.* The start state 没打过 types no baseline, so nothing in the
   attempt shows a key that comes late from the one before. Every such attempt is listed that directly follows, in the
   test window of the same batch, one that read 没出字, 判不了 or 无效 or has no end, or a line that cannot be read. One is
   enough, and its cell is 测不了 in this run.
3. *The focus test failed,* in any run, as said above.

When the tool said 测到了 in a run and this took it away, no other run makes the cell 没测到: it is 测不了 until a run finds
it again. What the tool said is always listed beside it. The report also has a list of its own for every such 测到了,
with the run, the cell, how many of how many, and why it was taken away. It may have happened: what failed is the
test of the tool in that run, not the finding. It also names every cell for which no run that concludes it has all
attempts of the first round: for 测到了 a single failure is enough, and that says nothing about the attempts that were
not made.

**What a conclusion says.** It holds for one machine in the cloud: a Windows Server with next to nothing else running,
the versions in `env.json` and `versions.json`, and injected keys. Every sentence that quotes one says so.

## Self test

It belongs to one exe, known by its SHA-256, on one machine, known by the name its owner gave it. All its
groups have to be over, and those that have to pass have passed, before the first attempt of the same
machine, exe, host and pair. Attempts of two machines never go into one report. Where a self test is used,
the verdicts stored with it have to be those its raw fields give, in every group.

- **Focus.** In the middle of a slow probe another window with text in it takes the focus: once a window
  of another program (`other-window`), once another window or tab of the same one (`same-app`). The run
  must stop by itself with exit code 3 after at least one key and before the last, and the text of the
  other window must be unchanged. A host needs both kinds. One failure in any host, at any time, and nothing
  is measured with this exe any more; what it measured before does not count either. That is why every
  host that is going to be measured should be tested before the first attempt is made in any. It is an order
  of work, kept by whoever runs the tool, and no condition that the tool checks: a host that passes later takes
  nothing away from the attempts before it.
  The other window is read half a second after the run stopped. Another tab of `vscode` or `terminal` is read from a
  file, which may be later than that. So for `same-app` in these two the unchanged text says less: a key that went astray
  and was written down later would not be seen. That the run stopped by itself does not rest on it.
- **Not switched** (`unswitched`): ten attempts on 假切. All must read 旧语言 and count towards the wide N.
- **Preset** (`preset`): the target is selected once, and then ten attempts are made on 预切 without
  selecting it again. All must read 正确. They give the target's values.
  Text that arrives late is not told from that of the next attempt here, because no baseline is typed. That cannot make
  the group pass: nothing typed before its first attempt gives the target's text, so the first attempt that lacks its own
  reads 没出字.
- **Without the commit key** (`unsubmitted`), where the target is an input method: three attempts on
  预切 with the last key left out, so that the letters stay in composition. Each must show that they are
  not taken for typed text, in one of two ways. Where the host shows nothing yet: 没出字. Where it shows
  the letters: 判不了, with every raw field there and settled text whose commitment was not confirmed. In
  `notepad` and `vscode` the second way needs a whole Enter key sent after the last read of the text that counts,
  and a read that succeeded when that key had had its whole time and that ends without a line end. An attempt that
  is 判不了 for another reason shows nothing. The first way can be mistaken: where a host does show the letters, text that is
  later than `settle.timeout_ms` reads 没出字 as well. The tool lets that pass; "What the archive may take away" does not.
- **To learn from**, three attempts each where they apply: the preset target without the first key
  (`without_first_key`), and the preset target in its internal English mode (`latin_mode`).

Self tests use the start state 刚打过拉丁字母, a delay of 200 ms, and the probes above. On 预切 no
baseline is typed. An attempt without the commit key always waits for all of `settle.timeout_ms`.

## Numbers in use

| Field | Value | Meaning |
|---|---|---|
| `settle.poll_ms` | 100 | between two reads of the document |
| `settle.same_reads` | 3 | reads at the end that must agree |
| `settle.span_ms` | 400 | least time between the first and the last of them |
| `settle.timeout_ms` | 15000 | the first read after this is the last |
| `key_gap_ms` | 30 | between two keys |
| `expand.n` | 100 | decidable attempts of an expanded cell; not used in this version |
| `expand.min_boots` | 2 | boots they come from; not used |
| `expand.per_boot` | 30 | least attempts in each of these boots; not used |
| `bound.min_n` | 90 | least N for an upper bound; never reached in this version |
| `bound.min_boots` | 2 | boots it needs |
| `bound.per_boot` | 27 | least attempts of that N in each of these boots |
| `stop_after_bad` | 20 | bad attempts in a row that end a cell |
| `block` | 10 | attempts before the next cell's turn |

## Files

One JSON object per line, UTF-8. Times are ISO 8601 with a zone, up to microseconds. Integers are integers,
return values are hexadecimal strings such as `0x1`. A raw field that is absent or has the wrong type is
missing; the attempt is then 判不了, unless 无效 applies. In `focus` and in the states this goes for every single
value: a missing one takes nothing away from the others. When anything else that a line has to have is
absent or has the wrong type, the line cannot be read.

**`attempts/*.jsonl`.** The `event` of a line is 开始 (start), 结束 (end) or 坏行 (bad line). An attempt
writes its start line before anything is done and its end line afterwards.

- 开始: `attempt`, `batch`, `boot`, `time`, `machine`, `lab` (SHA-256 of the exe), the eight fields of the
  cell (`id`, `version`, `path`, `source`, `target`, `host`, `state`, `delay`), `target_kind` (`layout` or `ime`),
  `interactive`, `calibration` (the `id` of the self test's entry), `probe` (the keys, separated by
  spaces), `readback`.
- 结束: `attempt`, `id`, `version`, `time`, the verdict (`typing`, `call`, `pre_state`) and the raw fields:

| Raw field | Content |
|---|---|
| `permission` | `target not above tool` or `target above tool`; any other word is none |
| `focus` | list of checks: `step`, `ok`, `window`, `control`, `document` |
| `baseline_text` | what the baseline keys produced; the start state 没打过 does without it |
| `baseline_state` | the state before the switch; only 没打过 is judged by it |
| `returns` | one value per call: 甲 one, 乙 one, 丙 the profile's and then the message's |
| `pre`, `post` | the state before and after typing: `hkl`, `tsf`, `mode`, each a string or 读不到 (could not be read) |
| `scancodes` | set 1 codes of the keys, as numbers |
| `expected_events`, `injected_events` | two per key |
| `submit_time` | when the commit key was sent |
| `reads` | `time`, `ok` and `text` of every read; the text is what was added since the switch |
| `stable`, `committed`, `commit_evidence` | whether it settled, whether it was committed, and the proof |
| `enter_time` | `notepad` and `vscode` only: when the extra Enter key was sent |
| `enter_events` | the same hosts: how many events of that key were injected; two are the whole key |
| `after_enter` | the same hosts: `time`, `ok` and `text` of the last read after that key |

  Beside them, for people: `calls`, `key_times`, `mode_numbers` and `composition`, what the test window noted
  since the switch, or since the start when it did not come to a switch. Only a `focus_lost` in the last one
  takes part in the judgement; that it is not there is no missing field.
- 坏行: `attempt`, `time`, `file`, `sha256`, `reason`. It replaces an end line that was torn, whose bytes
  are kept in the folder `bad`.

A line that cannot be read counts as a bad line of the attempt it belongs to. That is the attempt whose
start line comes directly before it, or whose end line comes directly after it, as long as that attempt
lacks the one of its two lines that the bad one can stand for. An attempt that has ended owns no further
line; a second end line is refused, whatever stands before it. A bad line that belongs to no attempt is
charged to every cell of its file, and the report fails when that file names no cell.

**`attempts/*.log`.** Remarks: the input source a batch found and the internal modes in the tool's own
window, which it puts back (`before`; the modes in other windows it neither reads nor changes), why a
cell was skipped or given up, how the batch ended, and the owner's answer about a restart:
`{"kind": "no_reboot", "reference": "...", "answer": "..."}`.

**`selftest-<first 8 digits of the SHA-256>.json`.** `machine`, `lab`, `interactive`; `sentinels` with `host`,
`kind`, `time`, `exit`, `stopped`, `keys_pressed`, `keys_planned`, `before`, `after`; and `calibrations` with
`id`, `host`, `source`, `target`, `probe`, `readback`, `expected_source`, `expected_target`,
`target_values` and the groups named above. A group has `completed` and `trials`; a trial has `typing`,
`wide` and all raw fields. `readback` is one of these:

| Host | `readback` |
|---|---|
| `lab` | `text of the control, asked inside its process` |
| `notepad`, `chromium` | `text of the focused field through UI Automation` |
| `vscode` | `file the editor saves after every change` |
| `terminal` | `characters the terminal delivers to a console program` |

**A file of cases.** `lab report --json CASES` takes everything from one file: one line with `event` 协议
(protocol) and the fields of the block below, one line with `event` 自检 (self test) and the fields of a
self test file for each of those, and the lines of the attempts. Its end lines may leave out the whole
verdict. Everywhere else a verdict has to be there and to be the one the raw fields give.

## The protocol

```json
{
  "version": "15",
  "changes": "Since version 14: more ways are closed in which the program that draws the conclusions could say more than was measured, and no rule for judging an attempt or a cell within a run changed. A self test that did not come to an end of its own counts as a focus test that failed also when its end was written down, and so does one whose file is missing. Only the archives of runs that began are given to the program; every run writes down which of those before it did, and takes the next number and no other. A run whose conclusion for a cell was taken away does not show that all its attempts were made, and a cell that used up its attempts lacks those that gave nothing. A wide failure in one run whose state could not be read keeps strict from 没测到 over all of them. Text that waits for the rest of it is late when the rest is. No attempt was made under version 14 that counts. Since version 13: the section on what was known before gives what the rehearsals under versions 12 and 13 read, and the number of attempts before them is corrected: version 13 said about 13,000. No rule, no cell and no number that the tool reads changed, and no attempt was made under version 13 that counts. Since version 12: how the conclusions are drawn from the archives became stricter, and no rule for judging an attempt or a cell changed. Every attempt is judged again there, and the report of the run has to come out the same. The next run follows as long as a cell is not concluded, and is no longer a choice; when one was started after every cell was concluded, nothing is concluded. The order of the runs is checked against what each of them saw before it. A re-run does not stand in for the run that it repeats, and nothing stands in for a run whose archive is lost. A self test that was killed counts as a focus test that failed. Late text counts with every pair of a host. A browser that did not answer has not said that it composes. A line that cannot be read counts as an attempt without text before a new field. A run does not begin without all its input sources. Every 测到了 that was taken away and every cell that lacks attempts is listed. No attempt was made under version 12 that counts. Since version 11: the data are collected in the cloud. Which run counts, how many there may be and how a cell is concluded over several of them is fixed in the section Which runs count, before the first one. Text is waited for 15000 ms instead of 3000, because in four self tests of Visual Studio Code the right text was in the file only after 3.2 to about 9.5 s; the rule does not ask which language it is in. The second round is not run, because it needs two starts of one machine; so expand.hosts is empty and no upper bound is given. The cell B-lab-zh-latin is new. It was added because the same call, tried outside the protocol, had reported success and switched nothing; it is the only thing here that was chosen by which language came out. The two input methods of one language are not measured. What the groups of the self test without a baseline and without the commit key cannot show, and what the text of another tab cannot, is said. No rule for judging an attempt or a cell changed, and no attempt was made under version 11 that counts. Since version 10: only the wording changed, and every rule is the same as in version 10. The part on stopping speaks of every injection, no longer of typing alone, and says where this version falls short of that and why it runs only in the cloud; it says that the tool neither reads nor changes the internal modes in other windows, and no longer that it cannot; and the three changes that version 10 left out here are added. No attempt was made under version 10 that counts. Since version 9: a read after the last one that counts takes nothing away from the extra Enter key either; the tool itself stops reading before it could make one. The rule for stopping says what happens when a check finds that the focus has left, and no longer that the next check always finds it. Three changes of the tool came with version 10 as well. What the test window notes once the tool has asked for the front is kept for the next focus check. After a stop because of the focus, a person or a fault, nothing is injected to put the input source back. Every mouse event that brings a window to the front has a look for a person right before it. No attempt was made under version 9 that counts. Since version 8: it says that a batch puts back the input source and the internal modes in the tool's own window, and not those in other windows; no rule changed, and no attempt was made under version 8 that counts. Since version 7: it says that a focus check lets one key through at most and that what changes after it has begun may send that key elsewhere; no rule for the judgement changed, and no attempt was made under version 7 that counts. Since version 6: a read after the first one at or past the time limit does not count, and that time runs from submit_time for the tool as well. All four parts of the focus are looked at while waiting, too. A focus that the test window noted as lost makes the attempt invalid and ends the batch. Nobody may be at the machine after a focus check either. That every host is tested before the first attempt is an order of work for whoever runs the tool. Version 6 was committed three times under the same number, before any attempt that counts: ad12d16; then 9b2dab1, where the stored verdicts of a self test have to be right where it is used, and every host is tested before the first attempt; then e47eff3, which only reworded what the rehearsals had changed. Since version 5: no attempt starts after 55 minutes of a batch, which version 6 did not list here. The upper bound needs 90 attempts, 27 in each of two boots, instead of 100 and 30, because one attempt without text ruled it out for good. An attempt needs one return value for every call of its path, and no more events than its keys make. Every group of the self test has to be over before the first attempt, its stored verdicts are all checked, and the reading of the mode needs three attempts. A focus test that fails takes away what the exe measured before, too. Since version 4: the extra Enter key proves something only when the whole key was injected, and how many events that were is stored. The group without the commit key needs every raw field. A baseline state that lacks a reading is a missing field and no failed baseline. A read that finds something else in focus ends the batch. Since version 3: attempts of the first round that do not belong to the wide N are made up for, up to a quarter more than n. Since version 2: the focused field inside the window is checked before the first key as well. The extra Enter key has a time of its own, and the line end has to be read within the time for reading after it. The preset target is selected once for a whole group. A self test only holds on the machine it was made on, and every attempt names its machine. In the group without the commit key a failed read after the Enter key no longer counts as noticed.",
  "sources": {
    "latin": {"kind":"layout","name":"US keyboard","id":"0409:00000409","baseline_keys":["enter","a","b","c"],"baseline_text":"\nabc"},
    "zh": {"kind":"ime","name":"Microsoft Pinyin","id":"0804:{81D4E9C9-1D3B-41BC-9E6C-4B40BF79E35E}{FA550B04-5AD7-411F-A5AC-CA038EC515D7}","baseline_keys":["enter","n","i","h","a","o","space"],"baseline_text":"\n你好","mode_key":"lshift"},
    "ja": {"kind":"ime","name":"Microsoft Japanese IME","id":"0411:{03B5835F-F03C-411B-9CE2-AA23E1171E36}{A76C93D9-5523-4E90-AAFA-4DB112F9AC76}","baseline_keys":["enter","n","i","h","o","n","g","o","enter"],"baseline_text":"\nにほんご"},
    "ru": {"kind":"layout","name":"Russian keyboard","id":"0419:00000419","baseline_keys":["enter","a","b","c"],"baseline_text":"\nфис"}
  },
  "pairs": [
    {"source":"latin","target":"zh","keys":["n","i","h","a","o","space"],"expected_source":"nihao ","expected_target":"你好","leak":{"head":"n","tail":null}},
    {"source":"zh","target":"latin","keys":["n","i","h","a","o","space"],"expected_source":"你好","expected_target":"nihao ","leak":null},
    {"source":"latin","target":"ja","keys":["n","i","h","o","n","g","o","enter"],"expected_source":"nihongo\n","expected_target":"にほんご","leak":{"head":"n","tail":"いほんご"}},
    {"source":"latin","target":"ru","keys":["g","h","b","d","t","n","space"],"expected_source":"ghbdtn ","expected_target":"привет ","leak":{"head":"g","tail":"ривет "}}
  ],
  "settle": {"poll_ms":100,"same_reads":3,"span_ms":400,"timeout_ms":15000},
  "key_gap_ms": 30,
  "expand": {"n":100,"min_boots":2,"per_boot":30,"hosts":[]},
  "bound": {"min_n":90,"min_boots":2,"per_boot":27},
  "stop_after_bad": 20,
  "block": 10,
  "cells": [
    {"id":"A-lab","version":"15","path":"甲","source":"latin","target":"zh","host":"lab","state":"刚打过拉丁字母","delay":200,"direction":"拉丁到中文","main":true,"n":30},
    {"id":"B-lab","version":"15","path":"乙","source":"latin","target":"zh","host":"lab","state":"刚打过拉丁字母","delay":200,"direction":"拉丁到中文","main":true,"n":30},
    {"id":"C-lab","version":"15","path":"丙","source":"latin","target":"zh","host":"lab","state":"刚打过拉丁字母","delay":200,"direction":"拉丁到中文","main":true,"factors":["delay","state","direction"],"n":30},
    {"id":"A-notepad","version":"15","path":"甲","source":"latin","target":"zh","host":"notepad","state":"刚打过拉丁字母","delay":200,"direction":"拉丁到中文","main":true,"n":30},
    {"id":"B-notepad","version":"15","path":"乙","source":"latin","target":"zh","host":"notepad","state":"刚打过拉丁字母","delay":200,"direction":"拉丁到中文","main":true,"n":30},
    {"id":"C-notepad","version":"15","path":"丙","source":"latin","target":"zh","host":"notepad","state":"刚打过拉丁字母","delay":200,"direction":"拉丁到中文","main":true,"n":30},
    {"id":"A-chromium","version":"15","path":"甲","source":"latin","target":"zh","host":"chromium","state":"刚打过拉丁字母","delay":200,"direction":"拉丁到中文","main":true,"n":30},
    {"id":"B-chromium","version":"15","path":"乙","source":"latin","target":"zh","host":"chromium","state":"刚打过拉丁字母","delay":200,"direction":"拉丁到中文","main":true,"n":30},
    {"id":"C-chromium","version":"15","path":"丙","source":"latin","target":"zh","host":"chromium","state":"刚打过拉丁字母","delay":200,"direction":"拉丁到中文","main":true,"n":30},
    {"id":"A-vscode","version":"15","path":"甲","source":"latin","target":"zh","host":"vscode","state":"刚打过拉丁字母","delay":200,"direction":"拉丁到中文","main":true,"n":30},
    {"id":"B-vscode","version":"15","path":"乙","source":"latin","target":"zh","host":"vscode","state":"刚打过拉丁字母","delay":200,"direction":"拉丁到中文","main":true,"n":30},
    {"id":"C-vscode","version":"15","path":"丙","source":"latin","target":"zh","host":"vscode","state":"刚打过拉丁字母","delay":200,"direction":"拉丁到中文","main":true,"n":30},
    {"id":"A-terminal","version":"15","path":"甲","source":"latin","target":"zh","host":"terminal","state":"刚打过拉丁字母","delay":200,"direction":"拉丁到中文","main":true,"n":30},
    {"id":"B-terminal","version":"15","path":"乙","source":"latin","target":"zh","host":"terminal","state":"刚打过拉丁字母","delay":200,"direction":"拉丁到中文","main":true,"n":30},
    {"id":"C-terminal","version":"15","path":"丙","source":"latin","target":"zh","host":"terminal","state":"刚打过拉丁字母","delay":200,"direction":"拉丁到中文","main":true,"n":30},
    {"id":"C-lab-0ms","version":"15","path":"丙","source":"latin","target":"zh","host":"lab","state":"刚打过拉丁字母","delay":0,"direction":"拉丁到中文","factors":["delay"],"n":30},
    {"id":"C-lab-50ms","version":"15","path":"丙","source":"latin","target":"zh","host":"lab","state":"刚打过拉丁字母","delay":50,"direction":"拉丁到中文","factors":["delay"],"n":30},
    {"id":"C-lab-500ms","version":"15","path":"丙","source":"latin","target":"zh","host":"lab","state":"刚打过拉丁字母","delay":500,"direction":"拉丁到中文","factors":["delay"],"n":30},
    {"id":"C-lab-fresh","version":"15","path":"丙","source":"latin","target":"zh","host":"lab","state":"没打过","delay":200,"direction":"拉丁到中文","factors":["state"],"n":30},
    {"id":"C-lab-english-mode","version":"15","path":"丙","source":"latin","target":"zh","host":"lab","state":"输入法停在内部英文模式","delay":200,"direction":"拉丁到中文","factors":["state"],"n":30},
    {"id":"C-lab-zh-latin","version":"15","path":"丙","source":"zh","target":"latin","host":"lab","state":"刚打过拉丁字母","delay":200,"direction":"中文到拉丁","factors":["direction"],"n":30},
    {"id":"C-lab-latin-ja","version":"15","path":"丙","source":"latin","target":"ja","host":"lab","state":"刚打过拉丁字母","delay":200,"direction":"拉丁到日文","factors":["direction"],"n":30},
    {"id":"C-lab-latin-ru","version":"15","path":"丙","source":"latin","target":"ru","host":"lab","state":"刚打过拉丁字母","delay":200,"direction":"拉丁到俄文","factors":["direction"],"n":30},
    {"id":"B-lab-zh-latin","version":"15","path":"乙","source":"zh","target":"latin","host":"lab","state":"刚打过拉丁字母","delay":200,"direction":"中文到拉丁","n":30}
  ]
}
```
