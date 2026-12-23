# Winux AI: native computer use

Status: **planned, nothing is implemented.** Added to the roadmap on 2026-12-23. This document holds the
goal, the proposed architecture, the measurements so far, the open decisions and the milestones. The
phases of the desktop itself stay in [the architecture](phase-0-architecture.md#5-roadmap) and are not
changed by it. What is marked *target* has not been measured, and *proposed* awaits approval.

## 1. Goal

AI is part of Winux, as the taskbar is: there from the first login, with nothing else to install, no
account, no API key and no internet connection needed for its basic functions. It can be turned off or limited.

**Computer use comes first.** The user says what they want in their own words, and an agent does it with
them on the desktop: it looks at what is needed, shows what it is about to do, does it, and checks the
result. A chat window alone is not the goal. The idea comes from
[Skydive](https://openai.com/index/meet-skydive/); its design, brand and code are not copied.

The *Companion* is how the user meets it. It works in two ways, with the same permissions:

| | Starts | Examples |
|---|---|---|
| **Interactive computer use** | The user asks | "Find the document I was editing yesterday", "What does this dialog mean?", "Open my development programs side by side" |
| **Proactive assistance** | An event, by fixed rules | A program crashed three times; one uses most of the memory. It offers help and never starts to observe or control anything by itself |

### Principles

1. The user sees what the agent does, and can pause, correct, stop or take over at any moment. **Input from
   the user always wins.**
2. The model proposes; ordinary code decides. Its output is untrusted input, and it cannot grant itself
   anything.
3. No unrestricted shell. Actions are a short list of typed operations, each checked before and after.
4. What Winux already knows comes first, then accessibility information, and pictures of the screen last.
5. Local by default. Nothing is sent anywhere. Remote services may become an option, never a requirement.
6. It must run on a modest CPU without a graphics card, and use close to no memory while idle.
7. If it is off, missing or crashes, the desktop works as before.
8. Collect the least that a task needs. No recording of keys, passwords, clipboard, microphone or screen.

## 2. Architecture (proposed)

```
winux-shell  ── Companion, activity, overlays, stop button
     |
winux-ai     ── sessions, permissions, actions, attention    (process per user, no inference inside)
     |  '── model process: llama.cpp, started when needed, ended when idle
     |
winux-compositor ── windows, capture, input for approved sessions
```

- **Nothing of this runs in the compositor or the shell.** They only offer interfaces. This continues the rule
  that a crash in one process never closes programs.
- **`winux-ai` is one crate at first**, with modules. Modules become crates when they earn it, as with the
  taskbar. It is started by `winux-session` (Phase 5); until then, as `scripts/run-shell.sh` does for the shell.
- **The model runs in a process of its own**, because it is C++ that reads large files, may use up the
  memory, and must give all of it back.

| Responsibility | Where | Notes |
|---|---|---|
| Lifecycle, health, timeouts, limited queues | `winux-ai` | Restarts the model process, less and less often |
| Inference interface | `winux-ai` | A trait, so the engine can be replaced |
| Model files: choose, verify, update, remove | `winux-ai` | See [open decisions](#6-open-decisions) |
| Resources: memory, threads, context, idle unloading | `winux-ai` | Goes by available memory, not installed memory |
| Sessions and the loop below, hand-over to the user | `winux-ai` | |
| Permissions | `winux-ai`, and again in the compositor | Never in the prompt |
| Actions: typed, validated | `winux-ai` calls existing crates | |
| Context for the model | `winux-ai` | Only what the task needs |
| Checking and parsing model output | `winux-ai` | The interface never shows raw output |
| Attention: whether to interrupt | `winux-ai` | Rules, not a model |
| Conversation, activity, overlays | `winux-shell` | |
| Memory, speech | Later | AI-09 |

### The loop

Understand, observe, plan, authorize, act, **verify**, then continue, ask or give up, and at the end say what
changed and what did not. Every step can be cancelled. Long chains of input events that nobody checks are ruled out.

If the user moves the pointer, types or changes the focus during an action that uses input, the session
pauses. It continues only when the user says so, and looks again first. The compositor enforces this,
since it sees the real devices. An observation carries the identity of its window and a counter; an action based
on an old one is refused.

### What it knows, and how surely

In this order: state from Winux itself; accessibility (AT-SPI); a picture of one window or region, when
asked for and shown by an indicator. Each fact keeps its origin: *known*, *reported by the program*, *guessed from a
picture* or *unknown*. With a guess, nothing of consequence is done without asking.

A text model cannot see. Pictures need a separate vision model, loaded only for that task, with a memory
budget of its own.

### Actions

Preferred in this order: typed operations of Winux; accessibility actions of the program; focus and windows
through the compositor; pointer and keys at coordinates, only in a session approved for it.

| | Examples | Rule (proposed) |
|---|---|---|
| Harmless | List windows, open a program, focus or arrange windows, read the battery | Allowed within a session |
| Visible to others or hard to undo | Fill in a form, change a setting, close a program | Asks each time, and shows what exactly |
| Not in the first version | Delete files, install, end processes, run commands, buy, enter passwords | Refused |

### When to interrupt

The Companion has to earn it. Rules look at importance, urgency, whether the user is busy, do not disturb,
how often something was shown, and whether there is something useful to do. What is ignored comes less often.

## 3. What Winux offers today

Checked in the code on 2026-12-23.

| Needed | Today | Missing |
|---|---|---|
| List, focus, minimize, maximize, close windows | `wlr-foreign-toplevel-management`, in `taskbar.rs` of the compositor | Position and size, moving, workspaces (Phase 4) |
| Events and commands between processes | `winux-ipc`, from the compositor to its clients | The other direction, and knowing who is connected |
| Find and open programs | `winux-apps`: search, launch with an activation token | Nothing for the first version |
| Battery, network, Bluetooth, sound, brightness | `winux-system` | Processes, memory, CPU |
| Notifications, do not disturb | `winux-shell` and `winux-system` | Notices of Winux itself |
| Overlays, panels | Layer shell, `winux-ui` | Overlays that let clicks through, tied to a window |
| Settings | `winux-config`, `winux-settings` | A page for AI |
| Pictures of the screen | Only in test builds (`--input-script`) | `image_copy_capture`, planned with the portals in Phase 3, part B |
| Pointer and keyboard input | Only in test builds | An interface for approved sessions |
| Accessibility | The bus starts inside Winux; nothing uses it | Reading AT-SPI. The controls of Winux itself have no accessibility information: not verified |

**Security today:** every Wayland program in a session can list and control windows, and place panels, because the
compositor does not restrict these protocols. That is common for this kind of desktop, but the agent must not rest
on it: before AI-05 adds capture or input, the compositor must know which client is `winux-ai`.
Those interfaces are never offered to ordinary programs. X11 programs can watch and control one another; Winux
cannot prevent that.

## 4. Hardware

| Profile | Memory | Plan |
|---|---|---|
| Entry | 4-8 GB | Small text model if memory allows, otherwise fixed functions only. No vision model expected |
| Standard | 8-16 GB | Small quantized text models, 0.5-2 billion parameters, CPU only. Vision on demand |
| Advanced | Above 16 GB | Larger models and the GPU, as an option |

These are assumptions for planning, to be replaced by measured requirements (AI-02).

Targets, not yet checked:

- At most about 1 GB more memory with a text model loaded and working: weights, context, buffers and
  processes together. A vision model has its own budget.
- Close to nothing while no model is loaded.
- The desktop stays smooth meanwhile.

The limit of 300 MiB for compositor and interface stays as it is. **AI is counted separately** and must not hide
in it, nor raise it.

## 5. First measurements

Preliminary, 2026-12-23: MacBook Air 8,2 (2019), i5-8210Y with 2 cores and 4 threads, 16 GB, Ubuntu 26.04, CPU only.
Model Qwen3.5 0.8B, `Qwen3.5-0.8B-Q4_0.gguf` (526.50 MiB, 752.39 M parameters). llama.cpp `fb681a34c`
(build 13657). `llama-bench -p 128 -n 128 -r 3`:

| Tokens per second | 2 threads | 4 threads | Difference |
|---|---|---|---|
| Reading the prompt (`pp128`) | 54.66 ± 3.92 | 86.02 ± 1.71 | +57.4% |
| Writing (`tg128`) | 18.42 ± 1.66 | 23.43 ± 3.26 | +27.2% |

Four threads are a promising start, not a decision: the computer has two cores, and what is left for the desktop was not
measured. In `llama-cli`, with a context of 2048 and other prompts, it wrote 14-17 tokens per second; the
two cannot be compared.

**Reading matters more than writing here.** At 86 tokens per second, a list of windows and tools of 1000 tokens
takes about 12 s before the first word (estimated from the table). Short prompts and reuse of what was
already read are therefore part of the design, not later tuning.

**Stray "thinking" text.** `llama-cli` printed `[Start thinking]` and a long reasoning. The template inside the
model file explains a likely cause: it opens a reasoning section only if `enable_thinking` is true, and
otherwise an empty one. It also defines a format for tool calls. To be confirmed in AI-02 by running it both ways. The
answer must be separated by the format of the model, never by deleting words.

**Not measured or tested yet:** peak memory and the 1 GB target, smoothness of the desktop, heat and throttling, battery, clean
answers, structured output, tool calls, loading and unloading, behavior when memory is short, accessibility,
capture, any vision model, and any complete task. No profile counts as approved before that.

### Files on the development computer

Reuse these; do not clone, download, update or delete them. They are for development only, and no path of
them belongs in Winux.

- `~/Projects/llama.cpp`, at `fb681a34c`, with `llama-cli`, `llama-bench`, `llama-server` and
  `llama-mtmd-cli` (pictures) in `build/bin`.
- `~/winux-ai-benchmark`: the model, and `results/` with the two tables above and the hardware. Its
  `inference.txt` is empty, so the `llama-cli` figures were noted by hand.

## 6. Open decisions

| # | Question | Recommendation so far | Evidence needed |
|---|---|---|---|
| 1 | Inference engine | llama.cpp: runs here, MIT, CPU only, has vision support. Behind an interface | Packaging, memory, updates |
| 2 | Where it runs | A process per user, and the model in another | Start time, peak memory |
| 3 | Linked in, or `llama-server` as a child | A child process. A local port would be open to other programs, so a Unix socket | Whether the server supports what is needed |
| 4 | Which text model | Qwen3.5 0.8B as the baseline (Apache 2.0 by its own metadata), then compare | Tool calls and structured output |
| 5 | One model for all, or several | One, until it proves too weak | The same tests |
| 6 | Is a model this small able to plan at all? | Unknown; **the largest risk**. If not: fixed commands with the model only choosing among them | Success rate over a fixed set of tasks |
| 7 | Vision model | None yet | Quality, memory and time on this computer |
| 8 | Smallest computer supported | Unknown | AI-02 on 4 and 8 GB, at least simulated |
| 9 | How the model of 500-600 MB arrives | A package of its own that the desktop package recommends: works offline, and can be removed | Limits of package hosts, size of updates |
| 10 | Origin, integrity and license of models | A list in Winux with checksum and license; no other file is loaded by itself | Review of each license |
| 11 | Capture and input interfaces | `image_copy_capture`, and a private protocol for input; both only for `winux-ai` | Trial in the compositor |
| 12 | How the compositor recognizes `winux-ai` | It starts it with a connection already open, instead of trusting names | Trial |
| 13 | Programs without accessibility information | Windows only, then pictures; say so openly | Survey of the everyday programs |
| 14 | User acts during a session | Pause, see above | Trial with users |
| 15 | What is kept | Nothing after the session, until AI-09 | |
| 16 | Different formats of models | One adapter per model family that keeps the parts apart | Second model |
| 17 | Actions of the first version | The harmless ones in the table | |
| 18 | Keeping the desktop smooth | Low priority, a limit on memory and threads (cgroup) | Frame times during inference |

## 7. Risks

- **The model misreads and acts.** Hence few actions, checks outside the model, and confirmation.
- **Text on the screen gives it orders.** A web page or file name can contain instructions. What was observed is
  passed on as data, never widens permissions, and tests must include hostile text.
- **Too slow to be useful** on two cores. AI-02 decides before anything is built.
- **Attention of one developer.** This is as much work as a phase. The desktop comes first.
- **llama.cpp changes fast.** Pin a commit, as with Smithay.

## 8. Milestones

Each needs a plan, approval and tests, like the phases. AI-01 and AI-02 touch no code of the desktop and
fit between other work. The rest waits for what it depends on.

| | Content | Depends on |
|---|---|---|
| **AI-01** Definition | This document; approval of the proposals and the open decisions | |
| **AI-02** Feasibility | The measurements missing above, clean answers, structured output, tool calls, a fixed set of tasks; other small models; vision models separately. *Ends with a decision to go on or not* | |
| **AI-03** Core | `winux-ai`: inference interface, model files, loading and unloading, limits, cancelling, working without a model | AI-02, Phase 1b |
| **AI-04** Companion | Conversation, activity, stop and pause, overlays, settings page | AI-03, window frames |
| **AI-05** Perception | Recognizing `winux-ai`; geometry and events; AT-SPI; capture of a window or region; several screens and scales | AI-03, Phase 3 part B |
| **AI-06** Computer use | Sessions and the loop, first actions, hand-over to the user, checking of results, hostile and broken model output | AI-04, AI-05 |
| **AI-07** Vision | Vision model on demand, explaining and highlighting; streaming only if a use proves it | AI-06 |
| **AI-08** Proactive | Events, rules for attention, feedback | AI-04 |
| **AI-09** Speech and memory | Push to talk; what is remembered can be seen, changed and deleted. No permanent listening | AI-06 |
| **AI-10** Release | Packages, offline installation, updates and going back, removal, tested hardware | Phase 5 |

*Exit:* on the MacBook Air and without a network, the user has a task with several programs done, sees every step,
interrupts it once by moving the mouse, and the desktop stays within its limits when AI is off.
