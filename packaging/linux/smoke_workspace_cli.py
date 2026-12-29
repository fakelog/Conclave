#!/usr/bin/env python3
"""Offline AppDir CLI read/write smoke in a fresh private XDG profile."""
import fcntl
import json
from pathlib import Path
import stat
import subprocess
import sys
import tempfile
import uuid


def smoke(appdir):
    launcher = Path(appdir).resolve(strict=True) / "AppRun"
    assert launcher.is_file()
    with tempfile.TemporaryDirectory(prefix="conclave-appdir-workspace-") as tmp:
        root = Path(tmp)
        for name in ("home", "data", "config", "cache", "state", "runtime"):
            (root / name).mkdir(mode=0o700)
        env = {"PATH": "/usr/bin:/bin", "HOME": str(root / "home")}
        for name in ("data", "config", "cache", "state"):
            env[f"XDG_{name.upper()}_HOME"] = str(root / name)
        env["XDG_RUNTIME_DIR"] = str(root / "runtime")

        def run(*args, check=True):
            return subprocess.run(
                [str(launcher), "--cli", *args], cwd=root, env=env,
                stdin=subprocess.DEVNULL, capture_output=True, text=True,
                timeout=15, check=check, umask=0o077,
            )

        assert json.loads(run("status").stdout) == {"accounts": 0, "rooms": 0, "messages": 0}
        workspace = root / "data/conclave/workspace.json"
        sidecar = workspace.with_name("workspace.json.dotpool-lock")
        assert sidecar.is_file() and not sidecar.is_symlink() and not workspace.exists()

        # Local metadata only: no credentials, server or provider transport.
        provider, name, endpoint, model = (
            "open_ai_compatible", "Synthetic AppDir account", "http://127.0.0.1:8765", "fixture-model",
        )
        account_id = uuid.UUID(run("add", provider, name, endpoint, model).stdout.strip())
        assert account_id.int != 0
        account = str(account_id)
        assert workspace.is_file() and not workspace.is_symlink()
        assert stat.S_IMODE(workspace.stat().st_mode) == 0o600
        assert stat.S_IMODE(sidecar.stat().st_mode) == 0o600
        persisted = workspace.read_bytes()
        rows = json.loads(persisted)["accounts"]
        assert len(rows) == 1
        assert {key: rows[0][key] for key in ("id", "provider", "name", "base_url", "model")} == {
            "id": account, "provider": provider, "name": name, "base_url": endpoint, "model": model,
        }
        # Fresh processes must load the exact same persisted account, without
        # rewriting bytes. A separate held lock must prevent a second write.
        status = {"accounts": 1, "rooms": 0, "messages": 0}
        assert json.loads(run("status").stdout) == status
        assert json.loads(run("chats", account).stdout) == {
            "active": None, "default": "Default chat", "sessions": [],
        }
        assert workspace.read_bytes() == persisted
        with sidecar.open("r+b") as held:
            fcntl.flock(held, fcntl.LOCK_EX | fcntl.LOCK_NB)
            rejected = run("add", provider, "Blocked synthetic account", endpoint, model, check=False)
            assert rejected.returncode != 0 and not rejected.stdout
            assert rejected.stderr.strip() == "workspace is locked by another Conclave process"
            assert workspace.read_bytes() == persisted
        assert json.loads(run("status").stdout) == status
        assert workspace.read_bytes() == persisted
        assert {path.name for path in workspace.parent.iterdir()} == {workspace.name, sidecar.name}
    print("Packaged CLI created and reloaded exact synthetic local metadata; held lock refused a second write")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: smoke_workspace_cli.py /path/to/Conclave.AppDir")
    smoke(sys.argv[1])
