# Review rubric

Used by `visual-reviewer` (per chapter), `judge` (per candidate) and animators
(self-review). Score each criterion 1 to 5, independently, before forming an
overall view. Use the JSON keys in brackets.

| Score | Meaning |
|---|---|
| 5 | Excellent; nothing to change |
| 4 | Good; small polish only |
| 3 | Acceptable but a viewer would notice a problem |
| 2 | Weak; hurts understanding or looks broken in places |
| 1 | Fails the criterion |

## Criteria

### 1. Matches the visual note [`visualNote`]
Every cue shows what its `visual` note asks for, at the moment the words are
spoken.
- 5: every cue matches note and speech timing.
- 3: most cues match; one or two are missing elements or out of sync.
- 1: the picture often contradicts or ignores the note.

### 2. Readability [`readability`]
Text at least `theme.size.small`, labels fit their boxes, no overlaps, all
content inside the safe area (60 px margins, key content above y = 620), at
most about 7 labelled things at once, sufficient contrast.
- 5: everything legible at a glance on every frame.
- 3: one or two frames crowded or a label clipped/overlapping.
- 1: text off stage, unreadable or overlapping on many frames.

### 3. Teaches the goal [`teachesGoal`]
A viewer who matches `audience` could state the chapter `goal` afterwards.
The visual makes the idea easier than words alone (shows mechanism, change,
cause and effect), not decoration.
- 5: the picture alone nearly explains it.
- 3: supports the narration but adds little.
- 1: distracting or misleading.

### 4. Consistency with shared.js [`consistency`]
Recurring objects use shared.js positions, names, sizes and colour roles;
colours mean the same as elsewhere; the chapter's first frame continues the
previous chapter's last.
- 5: indistinguishable in style from the other chapters.
- 3: one object in a different place, size or colour role.
- 1: looks like a different film.

### 5. Motion quality [`motion`]
Eased motion, one focal change at a time, staggered entrances, motions finish
within their cue, persistent objects stay put, no pops or teleports, no idle
stage during long cues, all timing cue-relative.
- 5: smooth, purposeful, calm.
- 3: some abrupt changes, crowded simultaneous motion or a static stretch.
- 1: jarring, chaotic, or timing hard-coded and drifting from speech.

### 6. Accuracy [`accuracy`]
What is drawn is correct: order of steps, direction of arrows, numbers,
labels, proportions where they matter. No visual simplification that teaches
something false.
- 5: correct throughout.
- 3: a minor imprecision a careful viewer might notice.
- 1: shows something false.

## Thresholds

- A chapter with any criterion at 2 or below gets fix items, always.
- A chapter averaging below 4 gets fix items for each criterion below 4.
- For best-of-N, the total of the six scores decides; ties go to
  `teachesGoal`, then `accuracy`. A candidate that does not pass
  `xp validate --chapter` loses unless all fail.
- Every fix item names the cue, the object and the expected result.
