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
