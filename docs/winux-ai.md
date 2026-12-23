# Winux AI: native computer use

Status: **planned**. Only one small part exists: forecasts of the weather in Start, recognized by fixed rules, see
[their description](STATUS.md#weather-forecast). Nothing else described here is implemented, and the desktop has no AI, no automation of
programs, no voice and no agents today. Added to the roadmap on 2026-12-23. This is the main specification
of the initiative. The phases of the desktop itself stay in
[the architecture](phase-0-architecture.md#5-roadmap) and are not changed by it.

How sure a statement is:

| Word | Meaning |
|---|---|
| *Exists* | In Winux today, checked in the code |
| *Measured* | Tried on the development computer, with the result given here |
| *Planned* | Intended, needs a plan and approval of its own |
| *Goal* | A number or quality to aim for, not measured |
| *Open* | Not decided, see [open decisions](#8-open-decisions) |

## 1. Product

> Users should not install AI into Winux. Winux should provide AI as a native part of its desktop experience.

Winux AI is a first-party capability of Winux Desktop, in the way the taskbar is. It is not a separate chatbot,
a plugin, a program of someone else or a service that the user manages. It appears in the shell, the taskbar,
notifications, window management and the settings.

A normal installation is to offer a usable baseline without Ollama, without setting up llama.cpp, without an API key
and without a cloud service. **Packaging and delivering the model are future work**, not something Winux
does already. Local inference and working offline are the defaults. Remote providers may become an option
later, and are never required by the desktop.

That inference runs in a process of its own protects the compositor. It is a detail inside Winux, not a second product.

### Native computer use

The center is an agent that works **with** the user while operating the desktop, not a chat window that can start
programs. The way of interacting is inspired by [Skydive](https://openai.com/index/meet-skydive/) of OpenAI. That is
product inspiration only: nothing here relies on knowing how it works inside, and its design and brand are not
copied.

The agent is to

- understand a request in the user's own words, and ask if it is unclear;
- perceive what the task needs, and no more;
- find and work with windows and programs;
- plan, and carry out what it is allowed to;
- show what it does and is about to do, on the desktop itself;
- check whether an action had the intended effect;
- let the user interrupt, correct or take over at any moment.

The *Companion* is how the user meets it, in two ways with the same permissions:

| | Starts | Examples |
|---|---|---|
| **Interactive computer use** | The user asks | "Find the document I was editing yesterday", "What does this dialog mean?", "Open my development programs side by side" |
| **Proactive assistance** | An event, by fixed rules | A program crashed three times. It offers help once the user pauses, see [when it may be active](#when-it-may-be-active) |

### Principles

1. **Active only when asked, or while the computer is not in use.** Decided by the user on 2026-12-23.
2. **Input from the user always wins.** Stopping works at once, without the model having a say.
3. Planning and permission are separate. The model proposes, ordinary code decides, and no agent can grant itself anything.
4. No unrestricted shell. Actions are a short list of typed operations.
5. Structured information before pictures, events before polling, ordinary code before a model.
6. The least data that a task needs. No recording of keys, passwords, clipboard, microphone or screen.
7. A modest CPU without a graphics card is enough for the baseline.
8. **Without AI the desktop is complete.** If it is off, has no model, fails to load one or crashes, everything else works as
   before.
9. Lightweight, modular and under the user's control, beside existing Linux distributions, as the rest of Winux.

### When it may be active

The rule of the project owner: the assistant acts only **if the user asks for help, or while the user is not using the
computer**. Being active means everything that costs or changes something: loading a model, computing, observing, acting,
and interrupting with a notice.

| State | How it is recognized | The assistant |
|---|---|---|
| **In use** | Input within the last 5 minutes, or a program that asks to stay awake, such as a video or a call | Does nothing by itself. No model is loaded. Events are only noted down by plain code |
| **Asked** | The user opens the Companion or answers its offer | Works on that request only, also while the computer is in use, and stops when it is done |
| **Not in use** | No input for 5 minutes, and no program that asks to stay awake | May do background work, within the limits below |
| **Off** | A switch in the settings and quick settings | Nothing, in any state |

- **Coming back ends background work at once.** The first key, movement or touch stops the current action and the computing; the model
  leaves memory soon after. Nothing is asked first, and work goes on only when the computer is idle again.
- A request is different: moving the mouse beside it does not cancel it. Only taking over the windows it is working on pauses it, as
  described in [the loop](#the-loop).
- The runtime decides this with plain code, and the Policy Engine checks it again before each action. The model has no say, and
  cannot ask for an exception.
- Not at rest are also: running on battery, a hot computer, a locked or sleeping session. Then there is no background work.
- **Background work only reads and prepares:** summaries, suggestions, an index of files. Nobody is watching then, so changing
  windows, files or settings needs a request, or an approval given beforehand for exactly that. What was done while the user was
  away is listed when they return. Decided by the user on 2026-12-23, as were the 5 minutes.

The compositor sees all input and can report idleness without telling what was typed. The usual protocols for it are
`ext-idle-notify` and `idle-inhibit`. Smithay has both; Winux does not offer them yet. Lock and
idle in Phase 3, part B, need the same.

## 2. Architecture (planned)

A **hierarchy**: one orchestrator that delegates to specialists. It is not a set of language models that run all the
time. Most parts are ordinary Rust code.

```
 winux-shell         Companion: entry point, progress, overlays, stop button
      |
 winux-ai            one process per user, contains no inference
      |- Orchestrator       understands, plans, delegates, checks the whole
      |- Agent Runtime      runs tasks: time limits, cancelling, resources, models
      |- Policy Engine      allows, asks the user, or refuses; plain rules
      '- specialists        GUI / System / File / Research, most without a model
      |            '-- model process: started when needed, ended when idle
      |
 winux-compositor    windows, focus, events; capture and input for approved sessions only
```

These are **responsibilities, not processes**. The first version is one crate with modules, `winux-ai`, and a
separate process only for the model, because that is C++ reading large files, may exhaust the memory, and must give
all of it back. More is split off only where isolation, upkeep or permissions justify it. Neither inference nor orchestration
ever runs in the compositor, which only offers narrow, explicit interfaces that check permission.

### Winux Orchestrator

The supervisor and planner. It

- understands the goal, and first **decides whether a model is needed at all**;
- splits larger requests into tasks, and picks a specialist or a fixed tool for each;
- delegates by a *task contract*;
- collects results with their evidence, and judges whether the whole goal was reached;
- tells the user how it goes, and passes on questions for approval.

A task contract is a typed message:

| Field | Content |
|---|---|
| Goal | What is to be true afterwards |
| Input | Only the context that the task needs |
| Allowed | The capabilities it may use, never more than the session has |
| Limits | Time, memory, number of steps |
| Check | How success is recognized |
| Result | Done, partly done, failed, refused or cancelled, with the evidence: what was observed, and how |

### Winux Agent Runtime

The machinery under the agents: which ones exist and what they can do, handing out tasks and collecting results, time
limits, cancelling, retries and failures, loading and unloading models, sharing out memory and CPU, and
the boundaries between agents. It limits queues, and retries only what does no harm when done twice.

### Specialists and native executors

| Specialist | Does | Model |
|---|---|---|
| **GUI / computer use** | Works with windows and controls: native interfaces, then accessibility, then pictures | Only for pictures, loaded on demand |
| **System** | Processes, CPU, memory, battery, services | None |
| **File** | Finds, reads, sorts files; changes only what was authorized | None for the work itself; perhaps a small one to summarize |
| **Research** | Gathers information, if there is a network and the user permits it. Not needed offline | A text model |

**An agent does not need a language model**, and none of these implies one of its own. The first version may have only the
orchestrator with fixed tools.

### Winux Policy Engine

Plain, deterministic code between every plan and every action. It enforces

- explicit capabilities, as few as possible, for the session and for each task;
- confirmation by the user before anything destructive, sensitive or visible to others;
- [when the assistant may be active](#when-it-may-be-active);
- limits on time and resources;
- cancelling, and the user taking over at once;
- a record of actions and results that the user can read, without private contents;
- the separation of planning and permission: a request by the orchestrator is a request like any other.

The compositor checks again on its side, so that a fault in `winux-ai` alone does not open the desktop.

| | Examples | Rule (proposed) |
|---|---|---|
| Harmless | List windows, open a program, focus or arrange windows, read the battery | Allowed within a session |
| Sensitive or visible to others | Fill in a form, change a setting, close a program | Asks each time, and shows what exactly |
| Not in the first version | Delete files, install, end processes, run commands, buy, enter passwords | Refused |

### The loop

Understand, observe, plan, authorize, act, **verify**; then continue, ask, or give up, and at the end say what changed and
what did not. Long chains of input that nobody checks are ruled out.

If the user moves the pointer, types or changes the focus while the agent uses input, the session pauses. The compositor
enforces it, since it sees the real devices. It continues only when the user says so, and looks again first. An observation carries
the identity of its window and a counter; an action based on an old one is refused.

## 3. Perception (planned)

Three layers that complement one another, in this order:

1. **Native awareness.** What Winux itself knows: windows, focus, state of programs, events of the desktop. Exact and cheap.
2. **Accessibility awareness.** The tree of controls that programs expose through AT-SPI, with names, roles, states and
   actions. Exact where it exists; many programs leave it incomplete.
3. **Visual awareness.** A picture of one window or region, looked at by a vision model, if the first two are not
   enough. Costly and uncertain. Video only if a task proves the need.

Native interfaces and accessibility are also preferred for acting: pressing a button by its name still works when the
window has moved, clicking at coordinates does not. Watching happens through events. There is no constant capture and no polling,
least of all on small computers. Capture is limited to the task and always visible to the user.

Each fact keeps its origin: *known*, *reported by the program*, *guessed from a picture* or *unknown*. With a guess, nothing of
consequence is done without asking.

## 4. Models

### Choosing one for each task

| Task | Handled by |
|---|---|
| Simple, known operations: "open Firefox", "battery?" | Rust code, no model |
| Understanding a request, light planning, sorting into categories | A small text model, where it adds something |
| Understanding a picture, finding a control in it | A vision model, on demand |
| Truly complex work | A stronger model, if one is there and the cost is justified |

The runtime chooses by kind of task, hardware, time, memory and what a model can do. On computers with little memory only one
model is loaded at a time; another one leaves first. Idle models are unloaded. **Choosing a model never changes what is allowed**: every action
passes the Policy Engine, whichever model proposed it.

### Candidates

None is chosen. None of the vision models has been downloaded or run, and nothing is known here about their fit with the llama.cpp
build below or with any memory goal.

| Candidate | For | State |
|---|---|---|
| Qwen3.5 2B (Q4_0) | Text, perhaps vision | *Measured* for text: 27 of 40 right, and 5 of 6 of the user's own; 1.5 GB |
| Qwen3.5 4B (Q4_0) | Text, perhaps vision | *Measured* for text: 39 of 40 right, but 3 of 6 of the user's own; 3 GB, slow |
| Qwen3.5 0.8B (Q4_0) | Text | *Measured*: too weak to choose actions, 15 of 40 right. See [the results](winux-ai-results.md) |
| Qwen3-VL 2B | Desktop and GUI perception | To be evaluated |
| UI-TARS 2B | Made for operating GUIs | To be evaluated |

Before one becomes a default, each of these is checked and written down: license, file format, support in the runtime, vision parts (projector), speed
on the CPU, memory of the whole process, finding controls correctly, and reliability of the actions that result.

### First measurements

Preliminary, 2026-12-23. MacBook Air 8,2 (2019), i5-8210Y with 2 cores and 4 threads, 16 GB, integrated graphics, Ubuntu 26.04, **CPU only**.
llama.cpp `fb681a34c` (build 13657), `Qwen3.5-0.8B-Q4_0.gguf` (526.50 MiB, 752.39 M parameters), `llama-bench -p 128 -n 128 -r 3`:

| Tokens per second | 2 threads | 4 threads |
|---|---:|---:|
| Reading the prompt (`pp128`) | 54.66 ± 3.92 | 86.02 ± 1.71 |
| Writing (`tg128`) | 18.42 ± 1.66 | 23.43 ± 3.26 |

**This is a microbenchmark of llama.cpp and no proof that Winux AI is feasible.** It says nothing about complete tasks, operating
programs, understanding pictures, tool calls, heat, or how the desktop feels meanwhile.

What it does suggest: at 86 tokens per second, a prompt of 1000 tokens takes about 12 s before the first word (calculated, not measured). So
prompts have to be short, and what was read already should be reused.

`llama-cli` also printed the model's reasoning (`[Start thinking]`) before the answer. With `llama-server` this is solved: it can turn
reasoning off, or return it apart from the answer. Showing it cleanly to a user has not been built.

Memory, unloading, structured output and smoothness were measured since, see [the results of AI-01](winux-ai-results.md).

**Not validated:** battery, other models, shortage of memory, accessibility, capture, any vision model, finding controls, and any complete task.

### Development files

On the development computer the runtime and the model exist already. **Reuse them**; do not clone, download, update or delete:

- `~/Projects/llama.cpp` at `fb681a34c`, with `llama-cli`, `llama-bench`, `llama-server` and `llama-mtmd-cli` (pictures) in `build/bin`;
- `~/winux-ai-benchmark`: the model, and `results/` with the output behind the table. `inference.txt` there is empty.

Build again only if something needed proves to be missing, then incrementally in that checkout, and say why. These paths are not
where a product looks: for users, runtime and model are packaged or managed by Winux itself.

## 5. Hardware goals

All of these are *goals* to validate, not specifications.

- CPU only is supported, and no dedicated graphics card is needed for the baseline.
- Computers with 8 GB of memory are an important target for the evaluation, and stay usable while AI works.
- Less than 1 GB of additional memory for the light, **text-only** profile where feasible: weights, context, buffers and processes
  together.
- Vision has a **separate budget, still unknown**. The 1 GB does not apply to it, and the two are measured apart.
- Close to nothing while no model is loaded.
- Model, context size, threads and scheduling adapt to the memory that is available, not to what is installed.
- The compositor stays stable and the desktop smooth.

| Profile to evaluate | Memory | Expectation |
|---|---|---|
| Entry | 4-8 GB | Fixed functions; a small text model if memory allows |
| Standard | 8-16 GB | Small quantized text models, vision on demand if it proves practical |
| Advanced | Above 16 GB | Larger models and the GPU, as an option |

The limit of 300 MiB for compositor and interface stays. AI is counted separately and must not hide in it.

## 6. What Winux offers today

Checked in the code on 2026-12-23. This is the ground for stage 2, not a part of AI.

| Needed | *Exists* | Missing |
|---|---|---|
| List, focus, minimize, maximize, close windows | `wlr-foreign-toplevel-management` in the compositor | Position and size, moving, workspaces (Phase 4) |
| Messages between processes | `winux-ipc`, from the compositor to its clients | The other direction, and knowing who is connected |
| Find and open programs | `winux-apps` | Nothing for the first version |
| Battery, network, Bluetooth, sound, brightness | `winux-system` | Processes, memory, CPU, services |
| Notifications, do not disturb | `winux-shell`, `winux-system` | Notices of Winux itself |
| Overlays, panels | Layer shell, `winux-ui` | Overlays that let clicks through, tied to a window |
| Settings | `winux-config`, `winux-settings` | A page for AI |
| Pictures of the screen, input | Only in test builds (`--input-script`) | `image_copy_capture`, planned with the portals in Phase 3, part B; input for approved sessions |
| Accessibility | Its bus starts inside Winux; nothing uses it | Reading AT-SPI. Whether the controls of Winux expose anything is not verified |

**Security today:** every Wayland program in a session can list and control windows and place panels, because the compositor does not restrict
these protocols. Before it offers capture or input to anyone, it must know which client is `winux-ai`, and never offer them to ordinary
programs. X11 programs can watch and control one another, which Winux cannot prevent.

## 7. Risks

- **The model is too weak to plan.** The largest risk with one this small. If so, it only chooses among fixed commands.
- **It misreads and acts.** Hence few actions, checks outside the model, confirmation and verification.
- **Text on the screen gives it orders.** Seen in a test: the 2B model obeyed an order hidden in a mail, see
  [the results](winux-ai-results.md#reading-mail). A model that reads the text of strangers gets no way to act. Web pages and file names can contain instructions. What was observed is data, never widens permissions,
  and tests include hostile text.
- **Too slow** on two cores. Stage 1 decides before anything is built.
- **More agents, more failure.** Each delegation costs time and tokens. A specialist is added only when a task fails without it.
- **One developer.** This is as much work as several phases. The desktop comes first.
- **llama.cpp changes fast.** Pin a commit, as with Smithay.

## 8. Open decisions

| # | Question | Leaning | Evidence needed |
|---|---|---|---|
| 1 | Inference engine | llama.cpp: runs here, MIT, CPU only. Behind an interface that allows others | Memory, vision, packaging |
| 2 | Linked in, or `llama-server` as a child | A child, over a Unix socket: a local port is open to other programs | Whether the server supports it all |
| 3 | Text model, vision model | None chosen, see [candidates](#candidates) | The checks listed there |
| 4 | One text model for all, or several | One, until it proves too weak | The same tests |
| 5 | Smallest computer supported | 8 GB as target | Measurements with 8 GB and 4 GB, at least simulated |
| 6 | How the model of 500-600 MB arrives | A package that the desktop package recommends: works offline, can be removed | Limits of package hosts, size of updates |
| 7 | Origin, integrity, license of models | A list in Winux with checksum and license | Review of each license |
| 8 | Capture and input interfaces | `image_copy_capture`, a private protocol for input | Trial in the compositor |
| 9 | How the compositor recognizes `winux-ai` | It starts it with a connection already open, instead of trusting a name | Trial |
| 10 | Programs without accessibility information | Windows only, then pictures; say so openly | Survey of everyday programs |
| 11 | What is kept | Nothing after the session, until stage 10; the record of actions stays local | |
| 12 | Different formats of models | One adapter per family that keeps the parts of an answer apart | A second model |
| 13 | Keeping the desktop smooth | Low priority, limits on memory and threads (cgroup) | Frame times during inference |
| 14 | Specialists as processes | Modules first | A case where isolation is needed |

## 9. Stages

A proposal, beside the phases of the desktop. **The order may change** with what stage 1 shows. Each stage needs a plan, approval and
tests, like the phases.

| Stage | Content | Waits for |
|---|---|---|
| **AI-01** Architecture and feasibility | Contracts; what the compositor and shell can offer; the missing measurements; evaluation of the candidates on a fixed set of tasks. *Ends with a decision to go on or not* | |
| **AI-02** Native foundations | Narrow interfaces for window state, focus, events; whether the computer is in use; reading accessibility; recognizing `winux-ai`. The interfaces for input and capture are designed here, but **stay closed until AI-03 can guard them** | AI-01, Phase 1b |
| **AI-03** Agent Runtime and Policy Engine | Task contracts, lifecycle, cancelling, time limits, permissions, fixed executors. Useful without any model | AI-02 |
| **AI-04** Local models | Interface to the engine, llama.cpp, loading and unloading, structured output, choosing by task and resources | AI-03 |
| **AI-05** Native computer use | One agent and the whole loop: perceive, find, act, verify. Accessibility first, pictures on demand. A plain way to see and stop it belongs to this stage | AI-04, Phase 3 part B |
| **AI-06** Companion | Entry point, taskbar, overlays, progress, conversation, taking over | AI-05, window frames |
| **AI-07** Hierarchical orchestration | Orchestrator with specialists, delegation, checked results, tasks of many steps | AI-05 |
| **AI-08** Proactive assistance | Events, Attention Manager: rules for whether to interrupt, quiet by default, only while the computer is not in use, aware of do not disturb, set by the user | AI-06 |
| **AI-09** More vision, and voice | Richer visual interaction, push to talk. Optional, loaded on demand. No permanent listening | AI-05 |
| **AI-10** Packaging, personalization, hardening | Managed runtime and models, offline installation, updates and going back, memory the user can see and delete, privacy, accessibility of Winux AI itself, other hardware | Phase 5 |

**Decided on 2026-12-23: Winux AI comes after the other phases.** What exists, the weather forecast, stays as it is.
At the least, everything on the list [required before Winux AI](STATUS.md#what-comes-next) has to work.

*Exit of the epic:* on the MacBook Air and without a network, the user has a task with several programs done, sees every step,
interrupts it once by moving the mouse, and the desktop keeps its limits when AI is off.
