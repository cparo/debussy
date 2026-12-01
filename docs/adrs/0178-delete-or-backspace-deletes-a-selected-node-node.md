# ADR-0178 — Delete or Backspace deletes a selected node; node dialogs have no Delete button

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-11-30
- **Issue:** —
- **Architecture:** [Node dialogs](../architecture/node-dialogs.md#node-dialogs)

## Context

This reverses [ADR-0108](0108-a-node-dialog-s-delete-button-is-in-its-tab-cycle.md), and the
confirmation [ADR-0089](0089-the-mixer-dialog-shows-narrow-numbered-strips-with.md) first asked
for, after further use of the node dialogs. ADR-0108 made a node deletable only through its
dialog's "Delete" button and a confirmation, and made Delete or Backspace on the patch board leave
a selected node alone. In use, the button and its footer bar took room from every dialog, and the
confirmation guarded against a mistake that undo already recovers: deleting a node and its
connections is one undo step, so ⌘Z restores it whole.

## Decision

- Delete or Backspace with a node selected on the patch board deletes it and its connections as
  one undo step, and closes its dialog. While text is being typed in a node's field or a name,
  the keys edit the text instead.
- A node dialog has no "Delete" button, footer bar or delete confirmation. Its Tab order holds
  only its controls; a dialog with none takes no keyboard focus.

## Alternatives considered

- **Keep the button and drop only the confirmation.** The footer bar would still take room from
  every dialog for an action the board's keys already give.
- **Let Delete open the confirmation.** It keeps a second step that undo makes unnecessary.

## Consequences

- A mistaken delete is recovered with ⌘Z, not prevented.
- Deleting a node needs the patch board to have the keyboard; there is no way to delete one from
  inside its dialog by keyboard alone.
