"""Read instrument status or export a headless NanoVNA sweep."""

import argparse
import csv
from dataclasses import asdict, replace
import json
import math
from pathlib import Path
import sys

from .client import DEFAULT_TIMEOUT
from . import NanoVNA, NanoVNAError


def _write_s1p(points):
    lines = ["# Hz S RI R 50"]
    previous_hz = 0
    for point in points:
        if point.frequency_hz <= previous_hz:
            raise ValueError("Touchstone frequencies must be positive and strictly increasing")
        if not (math.isfinite(point.s11.real) and math.isfinite(point.s11.imag)):
            raise ValueError("Touchstone S11 must be finite")
        lines.append(f"{point.frequency_hz} {point.s11.real} {point.s11.imag}")
        previous_hz = point.frequency_hz
    print("\n".join(lines))


def _normalize_s21(points, thru):
    """Remove complex tracking using a CSV captured with the same cables and grid."""
    with Path(thru).open(newline="", encoding="utf-8") as stream:
        rows = csv.DictReader(stream)
        result = []
        for point in points:
            row = next(rows, None)
            if row is None:
                raise ValueError("THRU has too few rows")
            try:
                hz = int(row["frequency_hz"])
                reference = complex(float(row["s21_real"]), float(row["s21_imag"]))
            except (KeyError, TypeError, ValueError) as error:
                raise ValueError("Expected frequency_hz, s21_real and s21_imag in THRU CSV") from error
            if hz != point.frequency_hz:
                raise ValueError("THRU and sweep frequency grids differ")
            if not math.isfinite(abs(reference)) or abs(reference) < 1e-12:
                raise ValueError(f"Invalid THRU reading at {hz} Hz")
            result.append(replace(point, s21=point.s21 / reference))
        if next(rows, None) is not None:
            raise ValueError("THRU has too many rows")
        return result


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="nanovna-serial", description=__doc__)
    parser.add_argument("--port", required=True, help="USB CDC port, such as /dev/ttyACM0 or COM3")
    parser.add_argument("--timeout", type=float, default=DEFAULT_TIMEOUT, help="Deadline per request in seconds")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("version", help="Read firmware version")
    commands.add_parser("rocker-status", help="Read switch contacts and click counters as JSON")
    commands.add_parser("cal-status", help="Read the active calibration and last scan corrections as JSON")
    sweep = commands.add_parser("sweep", help="Export a sweep as CSV or one-port Touchstone")
    sweep.add_argument("--format", choices=("csv", "s1p"), default="csv")
    sweep.add_argument("--thru", type=Path, help="Normalize complex S21 against a matching THRU CSV")
    sweep.add_argument("start_hz", type=int)
    sweep.add_argument("stop_hz", type=int)
    sweep.add_argument("count", type=int)
    args = parser.parse_args(argv)
    try:
        if args.command == "sweep" and args.thru and args.format != "csv":
            raise ValueError("--thru requires CSV output")
        with NanoVNA.open(args.port, timeout=args.timeout) as device:
            if args.command == "version":
                print(device.version())
            elif args.command == "rocker-status":
                print(json.dumps(asdict(device.rocker_status()), indent=2))
            elif args.command == "cal-status":
                print(json.dumps(asdict(device.calibration_status()), indent=2))
            else:
                points = device.sweep(args.start_hz, args.stop_hz, args.count)
                if args.format == "s1p":
                    _write_s1p(points)
                    return 0
                if args.thru:
                    points = _normalize_s21(points, args.thru)
                writer = csv.writer(sys.stdout)
                writer.writerow(("frequency_hz", "s11_real", "s11_imag", "s21_real", "s21_imag"))
                writer.writerows((p.frequency_hz, p.s11.real, p.s11.imag, p.s21.real, p.s21.imag) for p in points)
    except (NanoVNAError, ValueError, OSError, csv.Error) as exc:
        print(f"nanovna-serial: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
