# Script guide

How to write `explainer.json` cues. The script is heard, not read: the
narration carries the explanation and the animation shows it. Used by the lead
when writing and by the `script-critic` when checking.

## Shape

- 4 to 8 chapters. Each has an `id` (kebab-case, `[a-z0-9-]+`), a `title`,
  and a `goal`: one sentence saying what the viewer can explain afterwards.
- Chapter length **30 to 90 seconds** of narration (about 75 to 225 words at
  a normal pace of roughly 2.5 words per second). Whole explainer: about 3 to
  12 minutes.
- Arc: hook (why it matters, a question or a problem), mechanism in steps, a
  concrete worked example, consequences or trade-offs, a short recap that
  restates the goals.
- Each chapter opens by linking to the previous one ("So the client has
  asked. Now the server has to answer.") and ends on a line that lands the
  point.

## Cues

- **Cue ids**: `<chapter>-<n>`, numbered from 1 in order: `why-1`, `why-2`,
  `handshake-1`. Unique across the package. When you insert a cue later,
  renumbering is fine before animation starts; after animation, append a
  suffix (`handshake-3b`) instead, so animators' code stays valid.
- **One idea per cue.** A cue is one beat of the animation: one thing
  appears, moves or changes. If you need "and then", it is probably two cues.
- **8 to 25 spoken words** per cue. Shorter cues feel choppy; longer ones
  leave the picture static.
- **Caption (`text`) under 160 characters.** It is shown on screen as written.
- **`visual`** on every cue: a concrete note to the animator, in present
  tense, naming objects, positions and motion. Good: "A SYN packet leaves the
  client and travels right to the server; the server box pulses blue when it
  arrives." Bad: "Show the handshake."
- `gapAfter` (default 0.35 s): add a longer pause (0.6 to 1.2 s) after a key
  idea or before a chapter's last line. `minDur`: use when the animation needs
  longer than the words, for example a packet crossing a long path.

## Spoken style

- Short sentences, active voice, concrete subjects: "The server replies", not
  "A reply is sent".
- Say it the way you would explain it across a table. Contractions are fine.
- No parentheses, footnotes, lists read aloud, or "see above". "On the left"
  is fine only if the animation really puts it on the left.
- Numbers as people say them: "about two hundred milliseconds".
- Address the viewer sparingly ("you"); never "in this video".
- Prefer the familiar word; when a technical term matters, use it on purpose.

## Jargon and acronyms

- **Define jargon before (or as) you first use it**, with a picture the
  animator can draw: "A port, a numbered door on the machine, ...". After that,
  use the term consistently; never switch synonyms.
- **Acronyms**: spell out on first use if the audience does not know them.
  Make TTS say them right:
  - Package-wide: `lexicon.json` at the package root, e.g.
    `{ "TCP": "T C P", "SYN": "sin", "nginx": "engine x" }`. Applied to all
    TTS text automatically.
  - One-off: the cue's `say` field with the full spoken text, e.g.
    `"text": "The ACK confirms receipt."`, `"say": "The ack confirms receipt."`.
- Code, symbols, units and maths always need `say` or the lexicon:
  `"text": "x² + y²"`, `"say": "x squared plus y squared"`.

## Checkpoints (end-of-chapter questions and "try it" moments)

Watching passively teaches less than doing, so most chapters end with a
`checkpoint` (CONTRACT section 2): the player pauses there and the viewer
answers before moving on.

- Give one to every chapter that teaches something checkable. Skip a chapter
  that is only a hook or only a recap.
- `quiz` (the default): one question on the chapter's `goal`, answerable
  from that chapter alone. 3 or 4 `choices`, one clearly right; wrong choices
  are real misconceptions from the research, not jokes. Similar length and
  form, so the right one does not stand out. Vary the right position.
  `explain` says in one sentence why the answer is right.
- `try`: when the idea is about manipulating something (drag the arm, fold
  four steps into three, move a slider and watch the result). Use at most one
  or two per explainer. The `prompt` is a concrete task with a clear end
  ("drag step 3 onto step 2"), the `hint` names what to grab, and `explain`
  says what the viewer just showed. The chapter's animator builds it as
  `tryIt`.
- Checkpoints are not narrated. Keep `prompt` under about 120 characters and
  choices short enough for one line each.

## Checklist before handing to review

- [ ] Every chapter has a `goal`, 30 to 90 s, linked opening, landing close.
- [ ] Every cue: one idea, 8 to 25 words, caption under 160 characters,
      concrete `visual` note.
- [ ] Every term defined before use; every acronym in the lexicon or `say`.
- [ ] Cue ids `<chapter>-<n>`, unique, in order.
- [ ] `quiz`: 3 to 6 questions, each answerable from the narration alone and
      tied to a chapter goal.
- [ ] `checkpoint` on every chapter that teaches something checkable:
      quiz with 3 to 4 choices, `answer` and `explain`; at most one or two
      `try`.
- [ ] `sources`: the primary sources the facts came from.
- [ ] `xp validate <slug> --json` shows no errors for `explainer.json`.
