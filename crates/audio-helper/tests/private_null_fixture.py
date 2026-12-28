#!/usr/bin/env python3
"""Hosted isolated Linux test ONLY; generates zero PCM bytes, no hardware."""
import hashlib
import json
import os
from pathlib import Path
import selectors
import shutil
import signal
import subprocess
import sys
import tempfile
import time

root = Path(__file__).resolve().parent
if len(sys.argv) != 3:
    raise RuntimeError("Need explicit fixture helper and extracted signed distro SDK")
helper = Path(sys.argv[1]).resolve(strict=True)
sdk = Path(sys.argv[2]).resolve(strict=True)
libdir = sdk / "usr" / "lib" / "x86_64-linux-gnu"
modules = libdir / "pipewire-0.3"
spa = libdir / "spa-0.2"
if not all(p.is_dir() for p in (libdir, modules, spa)):
    raise RuntimeError("Extracted private SDK incomplete")
if not helper.is_file():
    raise RuntimeError("Need explicit fixture-null helper binary")
# Build artifact sibling config must be dedicated, not an installed app.
client_cfg = helper.parent / "conclave-audio-config"
client_cfg.mkdir(exist_ok=False)
shutil.copyfile(root.parent / "assets" / "conclave-audio.conf",
                client_cfg / "conclave-audio.conf")
procs = []
def launch(args, env, **kw):
    p = subprocess.Popen(args, env=env, start_new_session=True, close_fds=True, **kw)
    procs.append(p)
    return p
def call(args, env):
    return subprocess.check_output(args, env=env, timeout=2, close_fds=True, input=b"", stderr=subprocess.PIPE)
def terminate(p):
    if p.poll() is None:
        os.killpg(p.pid, signal.SIGTERM)
        try:
            p.wait(timeout=2)
        except subprocess.TimeoutExpired:
            os.killpg(p.pid, signal.SIGKILL)
            p.wait(timeout=2)
def main(tmp):
    runtime = tmp / "runtime"
    runtime.mkdir(mode=0o700)
    daemon_cfg = tmp / "daemon"
    daemon_cfg.mkdir(mode=0o700)
    shutil.copyfile(root / "private-null.conf", daemon_cfg / "fixture.conf")
    base = {"XDG_RUNTIME_DIR": str(runtime), "LANG": "C",
            "PIPEWIRE_MODULE_DIR": str(modules), "SPA_PLUGIN_DIR": str(spa),
            "LD_LIBRARY_PATH": f"{libdir}:{modules}"}
    def cfg(path, name):
        return {**base, "PIPEWIRE_CONFIG_DIR": str(path), "PIPEWIRE_CONFIG_NAME": name}
    cli_cfg = cfg(client_cfg, "conclave-audio.conf")
    daemon_env = cfg(daemon_cfg, "fixture.conf")
    # Only extracted signed distro executables. No host session manager,
    # ALSA modules loaded, inherited runtime, network or codecs.
    binaries = {n: str(sdk / "usr" / "bin" / n) for n in ["pipewire", "pw-dump", "pw-link"]}
    if any(not Path(n).is_file() for n in binaries.values()):
        raise RuntimeError("Official PipeWire CLI package missing")
    with (tmp / "daemon.log").open("wb") as log:
        daemon = launch([binaries["pipewire"]], daemon_env, stdout=log, stderr=log)
        deadline = time.monotonic() + 5
        while not (runtime / "pipewire-0").is_socket():
            if daemon.poll() is not None or time.monotonic() >= deadline:
                raise RuntimeError("Private null daemon failed")
            time.sleep(.05)
        sinks = json.loads(call([str(helper), "--fixture-probe-v1"], cli_cfg))
        assert len(sinks) == 1 and sinks[0]["name"] == "conclave-fixture-null"
        target = sinks[0]
        # Peer identity must be the exact private daemon PID.
        assert target["peer"]["pid"] == daemon.pid
        pcm = bytes(48000 * 2 * 2) # One second of zero PCM; never music or host audio.
        header = {"target": target, "rate": 48000, "channels": 2,
                  "frames": 48000, "pcm_sha256": hashlib.sha256(pcm).hexdigest()}
        with (tmp / "request").open("w+b") as request, (tmp / "helper.err").open("wb") as err:
            request.write(json.dumps(header).encode() + b"\n" + pcm)
            request.seek(0)
            p = launch([str(helper), "--fixture-play-v1"], cli_cfg,
                       stdin=request, stdout=subprocess.PIPE, stderr=err)
            with selectors.DefaultSelector() as sel:
                sel.register(p.stdout, selectors.EVENT_READ)
                if not sel.select(timeout=5):
                    raise RuntimeError("Fixture stream creation timed out")
                event = json.loads(p.stdout.readline())
                assert event["phase"] == "waiting-for-link"
                node = event["node"]
                # pw-dump/pw-link use the same exact minimal client config in
                # this private runtime; no host runtime can be inherited.
                deadline = time.monotonic() + 3
                while True:
                    graph = json.loads(call([binaries["pw-dump"]], cli_cfg))
                    def ports(id_, direction):
                        result = {}
                        for obj in graph:
                            props = obj.get("info", {}).get("props", {})
                            if str(props.get("node.id")) == str(id_) and props.get("port.direction") == direction:
                                channel = props.get("audio.channel")
                                if channel in ["FL", "FR"]:
                                    assert channel not in result
                                    result[channel] = obj["id"]
                        return result
                    source = ports(node, "out")
                    sink = ports(target["node"], "in")
                    if set(source) == set(sink) == {"FL", "FR"}:
                        break
                    if time.monotonic() >= deadline:
                        related = []
                        for obj in graph:
                            props = obj.get("info", {}).get("props", {})
                            if str(props.get("node.id")) in {str(node), str(target["node"])}:
                                related.append({
                                    "id": obj["id"],
                                    "direction": props.get("port.direction"),
                                    "channel": props.get("audio.channel"),
                                    "node": props.get("node.id"),
                                })
                        print("Private fixture port identities:", json.dumps(related[:16]), file=sys.stderr)
                        raise RuntimeError("Exact private stereo ports unavailable")
                    time.sleep(.05)
                for channel in ("FL", "FR"):
                    call([binaries["pw-link"], str(source[channel]), str(sink[channel])], cli_cfg)
                if not sel.select(timeout=9):
                    raise RuntimeError("Synthetic drain timed out")
                final = json.loads(p.stdout.readline())
                assert final == {"frames_submitted": 48000, "drained": True}
                assert p.wait(timeout=3) == 0
                print("Private null-sink zero PCM submitted and drained; no host device tested.")
def interrupted(_sig, _frame):
    raise KeyboardInterrupt("Private fixture interrupted")
signal.signal(signal.SIGTERM, interrupted)
signal.signal(signal.SIGINT, interrupted)
try:
    with tempfile.TemporaryDirectory(prefix="conclave-null-", dir="/tmp") as tmp:
        try:
            main(Path(tmp))
        except BaseException:
            for name in ("daemon.log", "helper.err"):
                path = Path(tmp) / name
                if path.is_file():
                    with path.open("rb") as log:
                        print(f"Private fixture {name}:", log.read(16384).decode("utf-8", "replace"), file=sys.stderr)
            raise
        finally:
            for process in reversed(procs):
                terminate(process)
finally:
    shutil.rmtree(client_cfg)
