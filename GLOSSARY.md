# Glossary

The words Switchyard uses for its domain, in the UI, the docs and the code. The contracts in `docs/contracts/` are the precise definitions; this file says what each word means and which words to avoid.

## Space

A named group of cards, with its own repositories, Claude profile and instructions. Shown with five fixed columns, one per state group.

The UI and the user docs say **space**. Commands, types, fields, events and database tables keep the older name **board** (`board_get`, `BoardId`, `boards`), by the owner's decision in issue #26: the rename was not worth the churn. Read `board` in code as "space".

_Avoid in the UI:_ board, project, workspace.

## Card

One unit of work in a space: a title, a draft prompt, the repositories it uses, and the agent session it runs. A card has exactly one session state at a time.

## Session state

The state of a card's session, written only by the state machine (`docs/contracts/state-machine.md`). Nine states: `draft`, `starting`, `running`, `needsPermission`, `waitingForMe`, `stuck`, `failed`, `stopped`, `ended`. A card is **live** while its process runs (`starting` to `stuck`).

## State group

One of the five fixed columns of a space, each holding the cards in some session states, always in this order: **Draft** (`draft`), **Working** (`starting`, `running`), **Needs me** (`needsPermission`, `waitingForMe`, `stuck`, `failed`), **Stopped** (`stopped`), **Ended** (`ended`). A card moves to another column only when its state changes. `StateGroup` in the contracts.

_Avoid:_ custom column, lane. Columns cannot be created, renamed or reordered.

## Stopped

The session ended because Switchyard caused it: the app quit, or crashed and found the process gone at the next start. A stopped card can be resumed or restarted like an ended one. It never notifies.

_Not the same as_ **Ended**.

## Ended

The session ended by the user's decision (the Stop button, `/exit`) or a normal close by the CLI.

## Card order

Inside a column and inside a view, cards are sorted by creation time, oldest first. There is no manual order and no dragging.

## View

A fixed list of cards from every space: Needs me, Working, Stopped, Recently ended, Drafts, Flagged and Favourites. Views can be narrowed by the **space filter**, one choice of spaces shared by every view; the counts in the panel always cover every space.

_Avoid:_ custom view, saved search. They were removed in issue #26.

## Flag

A mark on a card, with an optional message of up to 200 characters, set and cleared by the user. It stays through every state change, archive and move. It never changes the column, the order, notifications or keep-awake, and is never sent to the session.

## Favourite

A star on a card, set and cleared by the user, that lists it in the Favourites view. It has no message and is independent of the flag. Like a flag, it stays through every state change, archive and move, never changes the column, the order, notifications or keep-awake, and is never sent to the session.

_Avoid:_ favorite (American spelling), starred, pinned.

## Recent flag messages

The 10 most recently used distinct flag messages, shared by every card and space, offered when flagging a card.
