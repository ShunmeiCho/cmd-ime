# Recorded cases

Each `.jsonl` file holds what the Swift implementation did for one kind of decision, recorded from made-up
input. `tests/vectors.rs` calls the core with the same input and compares.

The first line says where the file comes from:

```json
{"class": "手势", "commit": "<40 hex: the Swift code recorded>", "recorder": "<path of the recorder from the repository root>", "sha256": "<of the recorder>", "seed": 1, "count": 2, "test": "every_recorded_case_comes_out_the_same_or_is_listed"}
```

`visibility_patch` and `patch_sha256` name a patch the recorder needed to reach a private function. Every
other line is a case:

```json
{"id": "gesture-r-0001", "kind": "random", "input": {"fn": "gesture.replay", "in": {}}, "expected": {"ok": []}}
```

- `id` is unique over all files. `kind` is `random`, `manual` or `constant`; a manual gesture case names what
  it covers in `case`, a random one lists the pauses between its events in `intervals_ms`.
- `input` names a function of `cmdime_core::api` and its input, and with `file` the text of a file to read.
- `expected` is the whole answer: `ok` with the result, or `error` and `about`. A key that holds nothing is
  left out, never null.
- What fired in a gesture case names its epoch, except a look at the indicator: the Swift code does not say
  which epoch asked for it.
- A random gesture that would run into two of the intended changes is cut before the second, so that every
  case that differs belongs to one.

`EXCEPTIONS.tsv` lists the cases that differ on purpose: the case, the number of the intended change, both
results and the test that covers the change. `constants.tsv` says where in the Swift code each recorded
table entry stands, `constants-lab-layout.tsv` the same for the Lab and the bubble layout.
