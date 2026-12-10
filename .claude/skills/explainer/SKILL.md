---
name: explainer
description: Make a new animated, narrated explainer package for a topic with a team of parallel subagents (research, script review, one animator per chapter, reviewers), then build, validate and publish it with the xp CLI. Use when the user asks for an explainer, an animated explanation or an explainer video about a topic.
argument-hint: "[--quality draft|standard|best] <topic>"
allowed-tools: Bash(xp *) Bash(mkdir -p workspace/*) Bash(cp -r *) Read Edit Write WebSearch WebFetch
---

# /explainer: make an explainer package

You are the **lead**. You run the pipeline below in the main session, own
every decision, and are the **only** agent that edits
`workspace/<slug>/explainer.json`, `scene/shared.js` and `scene/index.js`.
Subagents do focused work and report back.

Arguments: `$ARGUMENTS`

Read `docs/CONTRACT.md` (sections 1, 2, 6 and 8) once before starting if you
have not already in this session.

## Ground rules for the whole run

- **Wait for every subagent's result before starting the next stage.** Never
  move on while an agent from the current stage is still running, and never
  let a run end with agents outstanding.
- **Parallel means one message.** When a stage says "in parallel", send all
  of that stage's Agent calls in a single message.
- **Reviewers get artifacts, not reasoning.** Give them paths and the minimum
  context named below; never paste your own justification, the author's
  report, or other reviewers' findings.
- **Ownership:** each animator writes only `scene/ch-<its id>.js`; researchers
  only their `research/<angle>.md`; reviewers write nothing. After each stage
  that writes, check that only the expected files changed (`git diff --stat`
  if the workspace is tracked, otherwise compare file mtimes in `scene/`).
  Revert or redo anything written by the wrong agent.
- **Model rule:** the agent files already set models (Opus; Sonnet only for
  `script-critic`). Do not override them, and never use Haiku.
- **Never hard-code seconds** in scenes; everything is cue-relative.
- **Run log:** keep `workspace/<slug>/.xp/run.md` up to date (format at the
  end). Update it at the end of every stage. If it already exists when you
  start, this is a **resume**: read it and continue from the first stage not
  marked `done`. (`xp progress` appends `- progress ...` lines to it; keep
  them when you rewrite the file.)
- **Progress:** the GUI shows a live progress bar from `xp progress` lines.
  Call it at the start of every stage and whenever the count of finished
  items changes (one short Bash call; it never fails the run):

  ```bash
  xp progress <slug> "<stage>" [--done N --total M] [--message "<one line>"]
  ```

  Stage names, in order: `Researching`, `Writing the script`,
  `Reviewing the script`, `Making the draft voice`, `Building the shared scene`,
  `Animating chapters` (`--done` = chapters ready, `--total` = chapters),
  `Checking the package`, `Reviewing` (`--message "Round 1 of 2"`),
  `Fixing review notes`, `Final voice and publish`, `Done`. Use `--message`
  for anything the viewer should know, in plain words, e.g.
  `--message "Chapter 6 failed a check, fixing it"` or
  `--message "Draft voice not installed, using estimated timings"`.
  Report failures the same way before you handle them.

## Stage 0: parse arguments

From `$ARGUMENTS`: if it contains `--quality <level>` (`draft`, `standard`
or `best`), take the level and remove the flag; the rest is the topic.
Default level: `standard`. If the topic is empty, ask the user for one and
stop.

| Level | Researchers | Script review | Best-of-N | Review rounds |
|---|---|---|---|---|
| `draft` | 1 (`how-it-works`) | script-critic only | none | 0 (validator only) |
| `standard` | 2 (`how-it-works`, `confusions`) | script-critic + fact-checker | none | 1 |
| `best` | 3 (`how-it-works`, `confusions`, `worked-example`) | script-critic + fact-checker | 2 candidates per hard chapter, judge picks | 2 |

## Stage 1: brief and outline (lead)

Decide, from the topic and your own knowledge:
- `slug`: short kebab-case, `[a-z0-9-]+`, e.g. `tcp-congestion-control`.
  If `workspace/<slug>/` exists and has no run log, pick another slug.
- `title` (under about 60 characters), one-to-two sentence `summary`,
  `audience` (what they already know, what is new to them).
- 4 to 8 chapters, each with a kebab-case `id`, a `title`, and a `goal` (one
  sentence: what the viewer should be able to say afterwards). The arc:
  why it matters, then the mechanism step by step, then a worked example or
  consequence, then a recap.
- Mark chapters that are **hard** to animate (dense process, maths, many moving
  parts). Only matters at `best`.

Then run:

```bash
xp new <slug> "<title>"
xp progress <slug> "Researching"
```

(The first `xp progress` call is also how a headless run reports the slug it
chose: it prints `slug: <slug>`.)

(The Write tool creates `research/` and `.xp/` when you first write into them.)

Write `workspace/<slug>/.xp/run.md` with the brief and outline. Fill
`summary` and `audience` in `explainer.json` now (keep the template chapter
until stage 3).

## Stage 2: research (parallel)

`xp progress <slug> "Researching" --done 0 --total <researchers>`; update
`--done` as researchers return.

Spawn the researchers for the quality level **in parallel** (one message,
one `researcher` Agent call each). Each prompt contains: `slug`, topic,
audience, the outline (ids, titles, goals), and its `angle` with a one-line
scope:
- `how-it-works`: the mechanism, step by step, with exact names and numbers.
- `confusions`: misconceptions, newcomer questions, what popular explanations
  get wrong.
- `worked-example`: one concrete, traceable example with real values to
  animate.

Wait for all of them. Then read every `research/<angle>.md` and write
`workspace/<slug>/research/summary.md`: the facts the script will use, each
with its source, the misconceptions to address, the worked example, open
questions, and the source list. Adjust the outline if research changed your
mind.

## Stage 3: script (lead, then parallel review)

`xp progress <slug> "Writing the script"`. Read `reference/script-guide.md`.
Write the full script into
`workspace/<slug>/explainer.json` (shape in CONTRACT section 2): replace the
template chapter with your chapters; for every cue set `id`
(`<chapter>-<n>`), `text`, `say` when TTS needs help, `visual` (a concrete
note for the animator: what is on stage, what moves, what is highlighted),
and `gapAfter`/`minDur` only where a beat is needed. Give most chapters an
end-of-chapter `checkpoint` (a `quiz` question on its goal, or for at most
one or two chapters a hands-on `try`; see "Checkpoints" in the script guide).
Add `quiz` (3 to 6 questions that test the chapter goals) and `sources` from
the summary. Add `lexicon.json` for acronyms if needed.

```bash
xp validate <slug> --json
```

Fix every layer 1 and 2 error that concerns `explainer.json` (scene errors
about the template chapter file are expected until stage 5).

Then `xp progress <slug> "Reviewing the script"` and review **in parallel**
(one message):
- `script-critic`: prompt with `slug` only.
- `fact-checker` (not at `draft`): prompt with `slug` and `pass: script`.

Wait for both. Merge their findings yourself: apply every `error`, apply
`warn`s you agree with, ignore what conflicts with the brief. Facts beat
style when they conflict. Re-run `xp validate <slug> --json` until no errors
concern `explainer.json`.

## Stage 4: draft build (real timings)

```bash
xp progress <slug> "Making the draft voice"
xp build <slug> --draft --json
```

This gives `timeline.json` with real cue durations from the fast voice. If the
draft engine is not installed, run `xp build <slug> --engine none --json`
(estimated durations) and note it in the run log. Check chapter lengths
against the 30 to 90 s guide in `timeline.json`; split or trim cues and
rebuild if a chapter is far outside.

## Stage 5: shared scene (lead)

`xp progress <slug> "Building the shared scene"`.

Read `reference/style-guide.md`, `reference/patterns.md`,
`reference/scene-api.md` (and `web/runtime/v1/API.md` if it exists), and the
reference package `examples/how-tcp-handshake/scene/` if present.

Write `scene/shared.js`: `setup(stage)` returns the shared object with the
layout grid, named positions and sizes of every object that appears in more
than one chapter (for example `shared.pos.client`, `shared.pos.server`), the
colour roles for this film (from `theme.colors`), and optionally exported pure
drawing helpers for recurring objects (`export function drawHost(g, shared,
opts)`). Keep it pure and free of time.

Write `scene/index.js` importing every chapter in order:

```js
import { defineScene } from "xp:runtime/v1";
import shared from "./shared.js";
import why from "./ch-why.js";
// ... one import per chapter, in explainer.json order
export default defineScene({ shared, chapters: [why /*, ... */] });
```

Create a stub `scene/ch-<id>.js` for every chapter (a `defineChapter` with the
right `id` and an empty `render`) so the package resolves, and delete the
template's `scene/ch-intro.js` if no chapter is called `intro`. Run
`xp validate <slug> --json`; fix shared/index errors.

## Stage 6: animate (parallel, one animator per chapter)

`xp progress <slug> "Animating chapters" --done 0 --total <chapters>` before
spawning; after the animators return, report how many chapters are ready
(`--done <n> --total <chapters>`).

Spawn one `animator` per chapter **in parallel, all in a single message**.
Each prompt contains: `slug`, `chapter`, `mode: write`, which
`research/*.md` files are relevant, anything about how this chapter
connects to its neighbours that is not obvious from the script, and, for a
chapter with a `try` checkpoint, that it must define `tryIt` for that task. Do not
include the other chapters' plans.

At `best`, for each hard chapter also prepare candidates **before** spawning:

```bash
mkdir -p workspace/.candidates/<slug>/1 workspace/.candidates/<slug>/2
cp -r workspace/<slug> workspace/.candidates/<slug>/1/
cp -r workspace/<slug> workspace/.candidates/<slug>/2/
```

(Each copy keeps the folder name `<slug>`, which validation requires, and
sits outside the package so it is never published.)

and, instead of a main-package animator for that chapter, spawn two
animators for it (in the same single message as the others) with `pkg: workspace/.candidates/<slug>/<n>/<slug>` and
`candidate: <n>`, asking candidate 2 for a different visual approach. When
they return, spawn one `judge` per hard chapter (in parallel) with `slug`,
`chapter` and the two candidate paths. Copy the winner's
`scene/ch-<id>.js` into `workspace/<slug>/scene/` (Read then Write). Leave
`workspace/.candidates/` in place; it is never published. If the
judge suggests a `borrow`, send it to an animator in `fix` mode on the main
package.

Wait for every animator. Collect their `REQUESTS`; handle requests for
`shared.js`, `index.js` or `explainer.json` yourself (if you change cue text,
timing fields or ids, re-run stage 4's build).

## Stage 7: whole-package validation

```bash
xp progress <slug> "Checking the package"
xp validate <slug> --json
```

Route every error and warning with a `chapter` (or a `file` of
`scene/ch-<id>.js`) to that chapter's animator in `fix` mode, all affected
chapters **in parallel** in one message, each with only its own items (first
`xp progress <slug> "Checking the package" --message "Chapter <n> failed a check, fixing it"`,
naming the chapters by position, e.g. "Chapters 2 and 6 failed a check"). Fix
errors in files you own yourself. Repeat until `ok` is true. If the same
chapter fails three times, read its file and the errors yourself and decide
(simplify the visual note, or fix it directly).

## Stage 8: review (parallel) and fix rounds

Skip at `draft` (0 rounds). Otherwise run up to the level's number of rounds.
At the start of each round: `xp progress <slug> "Reviewing" --message "Round <r> of <rounds>"`;
before sending fixes: `xp progress <slug> "Fixing review notes" --message "<k> fixes in <c> chapters"`.

Prepare `workspace/<slug>/.xp/review/transcript.md`: the title, then for
each chapter a `## <title>` heading and its captions in order, one per line,
prefixed by the cue id (`[why-1] ...`). Nothing else: no visual notes, no
goals, no answers.

Spawn **in parallel** (one message):
- `learner`: audience, transcript path, the quiz **questions only**, the
  checkpoints **without answers** (per chapter: `prompt` and `choices` for a
  quiz, `prompt` for a try), and (if `xp snap --help` succeeds) permission to
  run `xp snap <slug>`.
- `fact-checker`: `slug`, `pass: final`.
- `visual-reviewer`: `slug`.

Wait for all three. Merge into **one fix list**, grouped by owner:
- Learner quiz answers: compare with the real `quiz` answers. Wrong or
  "cannot answer" points to the chapter whose goal covers it: strengthen its
  script or visuals.
- Learner checkpoint answers: a wrong pick means either the chapter did not
  teach it (strengthen the chapter) or the question is ambiguous (fix the
  `prompt`, `choices` or `explain` yourself). A try the learner could not
  work out from the prompt needs a clearer `prompt`/`hint` (yours) or a
  clearer affordance in `tryIt` (the animator). `lost` items become script fixes (yours) or visual fixes
  (the chapter's animator).
- Fact-check errors: script fixes (yours); visual facts go to the animator.
- Visual-reviewer fixes: by chapter; `crossChapter` items are yours.
- Drop duplicates and anything that contradicts the brief.

Apply your script fixes to `explainer.json` first. If any cue `text`, `say`,
ids, `gapAfter` or `minDur` changed, rebuild: `xp build <slug> --draft --json`.
Then send each chapter's visual fixes to its animator in `fix` mode,
**all in parallel in one message**, and wait for all. Go back to stage 7.
Log scores and the fix list in the run log for each round.

## Stage 9: final build and publish

```bash
xp progress <slug> "Final voice and publish"
xp build <slug> --json
```

This uses the voice in `explainer.json`. If the configured engine is not
installed or the build fails for TTS reasons, run
`xp build <slug> --draft --json` instead (or `--engine none` as a last
resort) and **tell the user** which voice was used and how to rebuild later
(`xp build <slug>` then `xp publish <slug> --force`). Then:

```bash
xp validate <slug> --json      # must be ok
xp publish <slug>
```

Run `xp progress <slug> "Done"`, mark the run log `done` and tell the user, briefly: the title and slug,
chapters and duration, the quality level, the voice used, anything left
unresolved, and how to watch it: `xp gui <slug>`.

## Run log format (`workspace/<slug>/.xp/run.md`)

```markdown
# <title> (<slug>)
quality: standard
topic: <topic as given>
audience: <...>

## Outline
- why: <title> - <goal> [hard]
- ...

## Stages
| stage | status | notes |
|---|---|---|
| 1 brief | done | |
| 2 research | done | how-it-works, confusions |
| 3 script | done | 34 cues; critic 6 fixes, fact-check 2 |
| 4 draft build | done | 5:42, kokoro |
| 5 shared | done | |
| 6 animate | in progress | done: why, syn; pending: ack |
| 7 validate | todo | |
| 8 review | todo | round 0/1 |
| 9 publish | todo | |

## Review rounds
### Round 1
- scores: ...
- fixes sent: ...

## Unresolved
- ...
```

Status values: `todo`, `in progress`, `done`, `skipped`, `failed: <reason>`.

## Reference files

- [reference/script-guide.md](reference/script-guide.md): cue rules for the script.
- [reference/style-guide.md](reference/style-guide.md): palette, type, layout, motion.
- [reference/patterns.md](reference/patterns.md): proven visual patterns with code.
- [reference/scene-api.md](reference/scene-api.md): runtime cheat sheet (full API in `web/runtime/v1/API.md`).
- [reference/rubric.md](reference/rubric.md): scoring rubric for reviewers and the judge.
