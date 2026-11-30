---
title: Actions
description: What an action file gets, and what it gives back.
---

`actions/<name>` or `actions/<name>@<version>`: an executable file, no
extension, in any language its first line names, or a WebAssembly module
(its first bytes `\0asm`), which itero runs itself, reaching only its memory
([WebAssembly actions](/guides/actions/#webassembly-actions)).

| It gets | |
|---|---|
| environment variables | its step's args, and the daemon's own environment; a value over 64 KB is on stdin only; `$event`, the event it waited for, when it runs again after waiting |
| stdin | `{"args": {...}}`, with `"event"` when it waited for one |
| `$ITERO_MEMORY` | a file it may keep things in, one per workflow |
| `$ITERO_WAITING_SINCE` | when it runs again after waiting |
| working folder | the workspace |
| `PATH` | the daemon's own `itero` first |

| It gives | |
|---|---|
| stdout | its result, the next step's `$output`: JSON when it is JSON, else the text, trimmed; `""` for nothing |
| stderr | while it runs, its last line is its progress, shown by `itero ws wf runs` (cut to 200 characters); when it fails, its end says why |
| exit `0` | done |
| exit `75` | not yet: the run waits for an event that agrees with what it printed (then its `$event`), or the hourly retry |
| any other exit | an error; the end of stderr says why |

A step may print nothing for 10 minutes and run for a day at most
(`quiet` and `most`: the workspace's [`limits`](/reference/itero-config/#limits),
or its step's own `limits`); a
lost or stopped step runs again, up to 3 times. A step with `"warm": true` runs a
Python or Node action's file again in a copy kept loaded, with the same result
and exit code ([Warm actions](/guides/actions/#warm-actions)). Built in, unless the workspace has an action of the name:
`#notify` (shows its args `text` and `title`), `#ai` (asks a model), `#browser`
(drives Chrome), `#load` (measures the machine and itero), `#forget`,
`#roll-log`, `#find-models` and `#record-load`. See
[Actions](/guides/actions/).
