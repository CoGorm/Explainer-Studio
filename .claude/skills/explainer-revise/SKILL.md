---
name: explainer-revise
description: Revise an existing explainer package from feedback notes (script, pacing, visuals, facts). Routes each note to the lead (script) or the owning chapter's animator (visuals) in parallel, then rebuilds, validates and republishes. Use when the user asks to change, fix or improve an existing explainer.
argument-hint: "<slug> [(scope: chapter <id>, cue <id>)] <feedback> [review notes]"
allowed-tools: Bash(xp *) Bash(mkdir -p workspace/*) Bash(cp -r *) Read Edit Write WebSearch WebFetch
---

# /explainer-revise: change a package from feedback

You are the **lead**. Same team, same rules as `/explainer`
(`.claude/skills/explainer/SKILL.md`): only you edit `explainer.json`,
`scene/shared.js` and `scene/index.js`; each animator writes only its own
`scene/ch-<id>.js`; parallel means all Agent calls of a step in **one
message**; **wait for every subagent's result** before the next step.

Arguments: `$ARGUMENTS`

## 1. Locate the package

The first word of the arguments is the slug (or a path); the rest is the
feedback. The arguments may also carry, as the GUI sends them:

- a scope right after the slug, `(scope: chapter <id>)` or
  `(scope: chapter <id>, cue <id>)`: limit the revision to that chapter or
  cue unless a note clearly needs more ("Redo visual" sends a cue scope and
  means: redraw that cue's visuals, keep the script);
- a block `Review notes from the player (t = seconds into the video):`
  followed by lines `- [<note id>] (t=<s>, chapter <id>, cue <id>) <text>`.
  Treat each line as one feedback note; its cue and chapter are already
  located. The GUI marks them resolved when the run succeeds, so address
  every one (or say in your final message why not).
- a note may end its location with `at x=<px> y=<px>`: the viewer paused
  and clicked that point of the 1280 x 720 stage (Studio's click-to-revise).
  "This", "here" or "this arrow" in the note means whatever the chapter
  draws at that point at time `t`. Find it in `scene/ch-<id>.js` (the
  element whose drawn position at that cue covers or is nearest to the
  point) and name it in the animator's fix item, with the coordinates.

If the arguments carry no notes block, also read unresolved notes from the
package's `notes.json` (`{"notes":[{"id","t","cue","chapter","text","resolved"}]}`)
only when the feedback says "use my notes" or is empty.

- If `workspace/<slug>/` exists, work there.
- Otherwise the package is only in the library: find it with
  `xp info <slug> --json`, and copy it into the workspace
  (`mkdir -p workspace` then `cp -r <library path> workspace/`), so the
  library copy stays untouched until you publish.

Append a `## Revision <n>` section to `workspace/<slug>/.xp/run.md` (create
the file if missing) with the feedback and a stage table: route, script,
build, animate, validate, review, publish.

**Progress:** report each step to the GUI with
`xp progress <slug> "<stage>" [--done N --total M] [--message "..."]`
(stages: `Reading the notes`, `Fact-checking`, `Editing the script`,
`Making the draft voice`, `Fixing chapters` with `--done`/`--total` = chapters
fixed / chapters to fix, `Checking the package`, `Reviewing`,
`Final voice and publish`, `Done`). Report problems with `--message`, e.g.
`--message "Chapter 3 failed a check, fixing it"`. Start now with
`xp progress <slug> "Reading the notes"`.

**Chapter fix (fast path).** When the arguments carry a chapter scope and
every note is about what is on screen (no wording, pacing, facts or voice),
this is a targeted visual fix: skip step 3 and the review round in step 5, spawn
only that chapter's animator in step 4, validate with
`xp validate <slug> --chapter <id> --json` and then the whole package, and in
step 6 skip `xp build` (the narration and timeline did not change), so only
`xp validate` and `xp publish <slug> --force` run. If a note does need the
script, take the normal path for that note only.

## 2. Route each note

Read `explainer.json`, `timeline.json` and `scene/shared.js`. For each note,
decide the owner and write it as a concrete fix item:

| Note is about | Owner | How to locate |
|---|---|---|
| wording, pacing, a missing step, pronunciation, a fact | lead (script) | cue ids in the note, or quote search in `text` |
| a time ("at 1:42") | look up the cue in `timeline.json` whose `[start, end)` contains it | then route by content |
| what is on screen in one chapter | that chapter's animator | the cue's `chapter`; `at x= y=` points at the element |
| a recurring object, colours, layout across chapters | lead (`shared.js`), then animators of affected chapters | |
| a fact you are unsure about | `fact-checker` first | |

Each animator fix item: cue id, what is wrong, the expected result. Keep the
user's intent; do not widen the scope.

If notes question facts, `xp progress <slug> "Fact-checking"` and spawn `fact-checker` (prompt: `slug`, `pass: final`,
the cue ids in question) and wait for it before editing the script.

## 3. Script and shared changes (lead)

`xp progress <slug> "Editing the script"`. Apply script fixes to `explainer.json` following
`.claude/skills/explainer/reference/script-guide.md`. Keep existing cue ids
stable; add new cues with suffixed ids (`handshake-3b`) so animators' code
stays valid; if you remove a cue, note which chapter's code references it.
Update `visual` notes where the picture should change. Apply `shared.js`
changes. Then:

```bash
xp validate <slug> --json
xp build <slug> --draft --json     # only if text, say, ids, gapAfter, minDur or voice changed
```

## 4. Animators (parallel)

`xp progress <slug> "Fixing chapters" --done 0 --total <n>`, then spawn one
`animator` per affected chapter, **all in one message**, each with
`slug`, `chapter`, `mode: fix`, and only that chapter's fix items (including
"cue X was removed/added" and "shared.js now provides Y"). Wait for all;
handle their `REQUESTS`.

## 5. Validate and review

```bash
xp progress <slug> "Checking the package"
xp validate <slug> --json
```

Route errors by `chapter` to animators in `fix` mode (parallel) until `ok`.
For large revisions (more than a third of the chapters, or any new chapter),
run one review round as in `/explainer` stage 8 (`visual-reviewer` ‖
`learner` ‖ `fact-checker`, in parallel) on the changed chapters, and apply
the fixes once.

## 6. Build and publish

```bash
xp progress <slug> "Final voice and publish"
xp build <slug> --json             # final voice; if the engine is missing, use --draft and tell the user
xp validate <slug> --json
xp publish <slug> --force          # replaces the library copy
```

Run `xp progress <slug> "Done"`. Tell the user what changed per note (one line each), anything you did not
change and why, the voice used, and `xp gui <slug>` to watch it.
