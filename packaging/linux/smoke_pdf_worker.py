#!/usr/bin/env python3
"""Offline packaged-binary PDF worker smoke; no workspace, provider or files read."""
import pathlib
import struct
import subprocess
import sys


def fixture():
    stream = b"1 0 0 rg\n10 10 80 40 re f\n"
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 60] /Resources << >> /Contents 4 0 R >>",
        b"<< /Length %d >>\nstream\n" % len(stream) + stream + b"endstream",
    ]
    data = bytearray(b"%PDF-1.4\n")
    offsets = []
    for index, obj in enumerate(objects, 1):
        offsets.append(len(data))
        data.extend(b"%d 0 obj\n" % index + obj + b"\nendobj\n")
    xref = len(data)
    data.extend(b"xref\n0 5\n0000000000 65535 f \n")
    for offset in offsets:
        data.extend(b"%010d 00000 n \n" % offset)
    data.extend(b"trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % xref)
    return bytes(data)


def smoke(binary):
    executable = pathlib.Path(binary).resolve(strict=True)
    if not executable.is_file():
        raise SystemExit("Expected the exact packaged executable")
    source = fixture()
    request = b"CPDF\x01" + struct.pack("<IHHH", len(source), 0, 200, 120) + source
    # Invoke the extracted binary directly: AppRun's inherited library env is
    # deliberately not accepted by the private worker entry. No GUI startup.
    result = subprocess.run(
        [str(executable), "--internal-pdf-worker"],
        input=request, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        env={}, cwd="/", timeout=10, check=False,
    )
    if result.returncode != 0:
        raise SystemExit(f"Packaged PDF worker refused fixture (exit {result.returncode})")
    header = b"CPDR\x01" + struct.pack("<HHHHH", 0, 1, 200, 120, 0)
    if len(result.stdout) != len(header) + 200 * 120 * 4 or result.stdout[:len(header)] != header:
        raise SystemExit("Unexpected PDF raster framing")
    pixels = result.stdout[len(header):]
    if any(alpha != 255 for alpha in pixels[3::4]):
        raise SystemExit("Expected opaque document raster")
    if not any(pixels[i:i + 4] == b"\xff\x00\x00\xff" for i in range(0, len(pixels), 4)):
        raise SystemExit("Fixture red rectangle was not rendered")
    print("Packaged PDF worker rendered exact 200x120 synthetic raster; sandbox entry succeeded")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: smoke_pdf_worker.py /path/to/packaged/conclave")
    smoke(sys.argv[1])
