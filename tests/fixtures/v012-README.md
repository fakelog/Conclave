# Synthetic v0.1.2 compatibility fixture

These are generated test values only (not real credentials, accounts, user files,
or provider responses). The exact v0.1.2 source commit is
`496d872e24a007a96f9bae987214be6feda91bc4` (release tag v0.1.2).

To regenerate in an isolated checkout of that commit, copy `v012-generate.rs` to
`tests/upgrade_fixture_generate.rs` in the **old** checkout, and run:

```sh
UPGRADE_FIXTURE_OUTPUT="$(mktemp -d)" cargo test --locked --no-default-features \
    --test upgrade_fixture_generate -- --test-threads=1
```

The generator calls the old Store and Vault APIs, creates only temporary
synthetic local data, and performs no network operation. UUIDs, recovery times
and encrypted vault salt/nonce naturally differ between generations. Copy the
generated workspace.json and credentials.vault.b64 into these fixture names.
The old executable also writes old-recovered.json locally so its exact restart
transformation can be independently compared; it is not committed to avoid
duplicating history. The regression test checks all fields and only the
established recovery changes (Sending/Claimed => Unknown, interrupted group
queue cleared and paused). The fixture is an upgrade test, not a promise of
downgrade compatibility or a real-workspace migration operation.

Frozen hashes (SHA-256):
- workspace.json: `703476f439b2767e4fb18117f18c7e6fa165e12afcf8e904501596ee3633992f`
- credentials.vault (decoded): `2945481c658ee52102ea8749145525ea47bb5d1e0369766c80623c293bddecdf`
