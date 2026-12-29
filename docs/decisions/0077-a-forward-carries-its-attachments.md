# 0077: A forward carries its attachments

- **Date:** 2026-11-18
- **Status:** Decided. Aaron decided that forwarding mail carries its attachments, as mail does today; Claude made the technical choices, which Aaron delegates.
- **Spec sections:** 4.4, 4.5, 8.1, 8.3
- **Changes:** [0076](0076-attachments.md)

## Question

Decision 0076 kept spec 4.5's rule as it was: attaching a file needs `share` on it. A recipient of mail holds Viewer on its files, not `share`. So under 0076:

- forwarding by hand was refused for every file of someone else's, and the forwarder had to remove it;
- automatic forwarding (decision 0067) sent the words without the files or images.

Aaron, reviewing it: in a mail system, forwarding a message should include its attachments. That is how mail works today, and people expect it.

## Decision

- **A forward carries what it forwards.** Mail's forward, by hand or automatic, sends the original's words, images and attachments. The person forwarding by hand may leave files out.
- **Fields that pass attachments on.** A type may declare a top-level `ref` field `passes_attachments = true`. A mail item's `forwarded` does. Writing an object whose field names an original lets the writer attach, without `share`, each file the original attaches, while they can view the original.
  - What they were shown, they may pass on. Nothing more: a file they see some other way, which the original does not attach, still needs `share`.
  - A forward of a forward passes on what the forward attached, so a chain of forwards carries the files along.
  - The original must be live. Its files are read from its attachment links as the forward is written, in the same transaction.
- **`coldline-authz` decides,** with `check_attach`: `share` on the file, as granting Viewer needs; or the file is passed on from an original the writer may view. Never on a fixed container. The store finds which original attaches the file, and asks.
- **The file stays its owner's.** Its owner trashing it takes it from the original and every forward alike, as with any attachment (decision 0031).
- **Spec 4.5 changes:** attaching a file needs `share` on it, unless it is passed on from an object the writer can view, through a field that passes attachments on.

## Why

- **It is what people expect of mail,** and refusing a forward for its attachments would send them to work around it, by downloading and attaching the file again.
- **Passing on, not copying.** A forward could instead copy each file to the forwarder, who would then own the copy and could share it. That would let anyone who can view a file make it their own, take it out of its owner's control, and escape the policies that will follow the file (classification, retention, legal hold). Passing on keeps one file, held by its owner, reached through each message that carries it.
- **Declared by the type, not inferred.** A rule for any reference would let someone pass on files by linking to any object they can see, in any app. Limiting it to fields a type declares keeps it to the places that mean "this carries that", today only Mail's `forwarded`.
- **In `coldline-authz`,** because only it decides access (spec 6.1). Its property tests check the rule against the reference model.

## Consequences

- **Model:** the field option `passes_attachments`, only on a top-level `ref` field; set on `coldline.mail.item`'s `forwarded`.
- **Authz:** `check_attach` and `roles::viewer`, with a property test against the reference model.
- **Store:** attaching a body's files asks `check_attach`, with the writer's access on an original that passes the file on.
- **Mail:** automatic forwarding sends the original's body and attachments unchanged.
- **Client and UI (0076's later pieces):** Forward fills the new mail's attachments with the original's, and the person may remove any.
