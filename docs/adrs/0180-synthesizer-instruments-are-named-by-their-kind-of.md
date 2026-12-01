# ADR-0180 — Synthesizer instruments are named by their kind of synthesis: FM Synth and Subtractive Synth

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-11-30
- **Issue:** —
- **Architecture:** [Subtractive Synth](../architecture/instruments.md#subtractive-synth)

## Context

The FM synthesizer (ADR-0177) was added beside the existing synthesizer, which was shown simply
as **Synthesizer**. With two synthesizers, that name no longer said which one it was, and read as
if the FM one were a variant of it. The developer asked for both to be named by the kind of
synthesis they do.

## Decision

- The instrument kind `synth` is shown as **Subtractive Synth**, and `fm` as **FM Synth**, in
  menus, node titles and the user guide.
- The architecture headings take the shown names. The kind ids that saved projects use
  (`synth`, `fm`) and the Rust types keep theirs.
- A future synthesizer kind is named the same way: its kind of synthesis, then "Synth".

## Alternatives considered

- **Keep "Synthesizer" and "FM Synthesizer".** The unqualified name suggests the subtractive
  synth is the default or only one.
- **"Subtractive Synthesizer" and "FM Synthesizer".** Longer in the menu and on node titles on
  the patch board, for no added meaning.
- **Rename the kind ids too.** It would change the saved format and need a migration, for a name
  users never see.

## Consequences

- Menus still list instruments alphabetically: FM Synth, Sampler, Subtractive Synth.
- The two instrument headings in the architecture, formerly Synthesizer and FM synthesizer, were
  renamed to match, and the source comments and ADR links citing them moved with them.
