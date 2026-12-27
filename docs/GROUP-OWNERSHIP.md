# Local group ownership

Stage 77 introduces the core ownership and observation boundary, not an enabled
end-to-end group Dot transport. A configured remote bot can have exactly one
active local owner (its direct view, or one group). Conflicting pre-upgrade
membership remains readable and can be repaired explicitly; no history is
deleted. Remote Dot profile/room aliases cannot bypass ownership.

Each membership has a durable random epoch and local join timestamp. An old
callback cannot reenter a new membership, including same-group rejoin. Old
snapshots without this metadata initialize conservative observation boundaries
when loaded. Empty archived rooms retain their history.

The canonical member DM transcript survives joining and leaving. Existing
private content is local display only, never automatically sent to other
bots. Future remote assistant observations can be projected using exact
member+remote IDs, exact route and membership epoch. ACK, activity events,
and uncorrelated assistant observations never finish a turn or start a relay.
The projected rows do not authorize arbitrary cross-account forwarding.
The following stages wire membership UI, durable sends, and observation.

## Stage 78 integration

The native UI routes a grouped account to the group instead of displaying a
second direct conversation. Member settings remain explicitly reachable;
a pinned remote conversation cannot be switched while owned. Current account
history is rendered locally in the group with a separate retained-history
label, with projected records and per-member dispatch journals filtered from
that section. All data remains available on leave. Membership and schedule
pause are persisted in the same snapshot; a blocked legacy owner is never
silently picked, and schedules must be manually re-enabled after leave.

For Dot members, the exact user-selected group prompt is durably journaled in
the canonical account before send. Only a validated remote user-message ID
becomes Accepted; that is not an assistant turn. Group-local, read-only
history observation follows the selected group and exact member epochs.
When an accepted group dispatch supplies an observed after cursor, even an
otherwise undated new row can be shown. Incoming assistant rows are associated
with the group owner once by stable member and remote ID. No unsolicited
observation triggers an automatic relay. Other explicitly queued user targets
can be sent with a separate Continue action. An automatic Dot-to-Dot causal
handoff still requires a verified reply relationship from the provider; this
stage does not invent one. No actual user account was contacted by the tests.

Native AppServer journal is persisted separately from the existing Calpico
conversation; UI/CLI integration is a later stage.

Stage 79 pins the last accepted member delivery to its durable membership
epoch and canonical journal ID, instead of deriving the cursor from wall
clock time. Observation workers carry a per-activation generation: Stop or
navigation invalidates late callbacks, and a send ACK cannot restart a
stopped watcher. A paged or skipped history result is explicitly shown as
incomplete; no unproven continuation cursor is fabricated. Added real
subprocess route-fence tests and a native offscreen membership regression.
