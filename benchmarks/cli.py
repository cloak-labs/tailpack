#!/usr/bin/env python3
"""Benchmark fresh build-time catalog CLI processes; alternate cases and verify every byte."""
import argparse
import datetime
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import re
import resource
import statistics
import subprocess
import tempfile
import time


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', action='append', required=True, metavar='LABEL=PATH')
    parser.add_argument('--config', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--threads', default='auto', help='Comma-separated auto or positive thread counts')
    parser.add_argument('--warmups', type=int, default=3)
    parser.add_argument('--runs', type=int, default=15)
    args = parser.parse_args()
    if args.runs < 3 or args.warmups < 0:
        parser.error('Use at least three measured runs and nonnegative warmups')
    thread_counts = args.threads.split(',')
    if any(value != 'auto' and (not value.isdecimal() or int(value) < 1) for value in thread_counts):
        parser.error('--threads must contain auto or positive integers')
    config = args.config.resolve()
    config_bytes = config.read_bytes()
    cases = []
    for argument in args.binary:
        label, separator, binary = argument.partition('=')
        if not separator or not label:
            parser.error('--binary must be LABEL=PATH')
        executable = Path(binary).resolve()
        for threads in thread_counts:
            cases.append({'label': label, 'binary': str(executable), 'binary_sha256': hashlib.sha256(executable.read_bytes()).hexdigest(), 'threads': threads, 'samples': []})
    expected = None
    catalog = None
    with tempfile.TemporaryDirectory(prefix='class-catalog-benchmark-') as directory:
        output = str(Path(directory) / 'catalog.json')

        def run(case):
            nonlocal expected, catalog
            command = [case['binary'], 'build', '--config', str(config), '--output', output]
            if case['threads'] != 'auto':
                command += ['--threads', case['threads']]
            usage = resource.getrusage(resource.RUSAGE_CHILDREN)
            started = time.perf_counter_ns()
            process = subprocess.run(command, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
            elapsed = (time.perf_counter_ns() - started) / 1e6
            consumed = resource.getrusage(resource.RUSAGE_CHILDREN)
            if process.returncode:
                raise RuntimeError(process.stderr.decode(errors='replace')[-3000:])
            content = Path(output).read_bytes()
            if expected is None:
                expected = content
                catalog = json.loads(content)
            if content != expected:
                raise RuntimeError('Catalog bytes changed across runs/cases; check source edits or semantic changes')
            if config.read_bytes() != config_bytes:
                raise RuntimeError('Configuration changed during the benchmark')
            match = re.search(rb'(\d+) entries, (\d+) tracked files, ([\d.]+) ms\s*$', process.stderr)
            if not match:
                raise RuntimeError('Missing CLI timing summary')
            return {'wall_ms': elapsed, 'user_ms': (consumed.ru_utime - usage.ru_utime) * 1000, 'system_ms': (consumed.ru_stime - usage.ru_stime) * 1000, 'cli_reported_ms': float(match[3])}

        for _ in range(args.warmups):
            for case in cases:
                run(case)
        # Reverse order every round to distribute drift across compared binaries.
        for round_number in range(args.runs):
            for case in cases if round_number % 2 == 0 else reversed(cases):
                case['samples'].append(run(case))
        for case in cases:
            if hashlib.sha256(Path(case['binary']).read_bytes()).hexdigest() != case['binary_sha256']:
                raise RuntimeError('A benchmark binary changed during measurement')
        for case in cases:
            case['summary'] = {}
            for metric in ['wall_ms', 'user_ms', 'system_ms', 'cli_reported_ms']:
                values = sorted(sample[metric] for sample in case['samples'])
                case['summary'][metric] = {'median': statistics.median(values), 'p95': values[math.ceil(len(values) * .95) - 1], 'min': values[0], 'max': values[-1]}
            print(f"{case['label']} threads={case['threads']}: {case['summary']['wall_ms']['median']:.1f} ms median, {case['summary']['wall_ms']['p95']:.1f} ms p95", flush=True)
        report = {'schema_version': 1, 'measured_at': datetime.datetime.now(datetime.timezone.utc).isoformat(), 'machine': {'platform': platform.platform(), 'logical_cpus': os.cpu_count()}, 'config': str(config), 'config_sha256': hashlib.sha256(config_bytes).hexdigest(), 'catalog_sha256': hashlib.sha256(expected).hexdigest(), 'catalog_fingerprint': catalog['fingerprint'], 'entries': len(catalog['entries']), 'tracked_files': len(catalog['sources']), 'output_bytes': len(expected), 'warmups_per_case': args.warmups, 'runs_per_case': args.runs, 'notes': ['Fresh CLI process and empty per-process caches each run; OS filesystem cache is warm.', 'Wall time includes process startup, analysis, diagnostics, serialization, atomic write/fsync, and teardown.', 'Every measured/warmup catalog is byte-identical; no CSS compilation or WordPress requests.'], 'cases': cases}
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + '\n')


if __name__ == '__main__':
    main()
