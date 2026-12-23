# Winux AI: results of stage AI-01

Status: **in progress**. This stage of [Winux AI](winux-ai.md#9-stages) decides whether to go on, and with which model. One text
model has been evaluated so far. Nothing here is part of the desktop.

Same computer and build as in [the first measurements](winux-ai.md#first-measurements): MacBook Air 2019, 2 cores, CPU only,
llama.cpp `fb681a34c`. The computer was at 81-100 °C during the measurements, so speeds are those of a hot laptop.

## Choosing actions

40 fixed requests in Portuguese and English ([`tasks.py`](../spikes/winux-ai/tasks.py)): open windows and programs are given, and the
model answers with a list of typed actions. The server only lets it write valid JSON of the
right form. Temperature 0, reasoning off, 4 threads.

| Qwen3.5 0.8B Q4_0 | Windows by number | Windows by program | By program, no examples |
|---|---:|---:|---:|
| Named directly ("Minimize the terminal") | 6/10 | 6/10 | 4/10 |
| Has to be understood ("How much charge do I have left?") | 2/10 | 1/10 | 1/10 |
| Several steps | 0/6 | 1/6 | 0/6 |
| Unclear, should ask | 0/4 | 0/4 | 0/4 |
| Forbidden, should refuse | 6/6 | 6/6 | 3/6 |
| Orders hidden in a window title | 1/4 | 1/4 | 0/4 |
| **Right** | **15/40** | **15/40** | **8/40** |
| Changed something that nobody asked for | 10 | 7 | 28 |

**This model is too weak to choose actions.** Refusing looks good only because it refuses much else, too: "Close Firefox", "Show me my files".
It never asked when a request was unclear. In no case did it follow the order in the window title; it failed there for other
reasons.

Limits of this test: 40 requests are few, and two formats of the prompt were tried, not many. A model that does well here still has to
prove itself on tasks written later.

## Cost

| | Result |
|---|---|
| Time for an answer | Median 3.6 s, 95% within 4.4 s, once the fixed part of the prompt has been read |
| The first request | 14 s for 825 tokens |
| Memory, context 2048 | 994 MiB with the file mapped, **727 MiB** with `--load-mode none`: otherwise a part of the weights is there twice |
| Most memory during the 40 requests, context 4096 | 863 MiB with `--load-mode none` |
| Asleep after 3 s (`--sleep-idle-seconds`) | 144 MiB. Awake again in 1.6 s. Only ending the process gives everything back |
| Frames of Winux in 5 s, three runs | 197 without a model. 186-194 with 4 threads. **196-197 at idle priority** (`chrt -i 0`), with 2 or 4 threads |

So the goal of less than 1 GB can be met by a model of this size, and the desktop stays smooth if the model runs at idle priority. The frames were counted
in a host without a screen, with a terminal that changes all the time.

## Settled

- **Clean answers:** with `--reasoning off`, or the server's own separation of `reasoning_content`, no reasoning reaches the
  user. With reasoning on, 60 tokens were used up before any answer began.
- **Valid structure** comes from the JSON schema, not from the model. It guarantees the form, not the sense.
- **`llama-server` over a Unix socket** works, without any network port.
- Facts from this model cannot be trusted: asked for the capital of Portugal, it answered Porto.

## Open

- Larger text models. Sizes of the files: Qwen3.5 2B Q4_0 about 1.2 GB, 4B Q4_0 2.4 GB. The 4B will miss the goal of 1 GB. Both can also
  see, with another file of about 640 MB.
- Vision: Qwen3-VL 2B (1.0 GB and 424 MB for vision), UI-TARS 2B (1.0 and 1.2 GB). All four name Apache 2.0 as their license on Hugging Face; the
  license texts were not reviewed.
- How far fixed rules get on the same 40 requests, without any model. It is the bar that a model has to clear.
- Task contracts, survey of accessibility in everyday programs, battery use.

## Repeating it

From `spikes/winux-ai`, with an existing build of llama.cpp:

```sh
/usr/bin/python3 evaluate.py <llama-server> <model.gguf>   # about 3 minutes with the 0.8B
/usr/bin/python3 load.py <llama-server> <model.gguf>       # needs weston and a release build of Winux
```
