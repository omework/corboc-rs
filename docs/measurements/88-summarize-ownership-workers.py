#!/usr/bin/env python3
"""Summarize completed ownership timing spans; never run compiler stages."""
import json
from pathlib import Path
import sys


def intervals(spans):
    events = sorted([(s['start_ns'], 1) for s in spans] +
                    [(s['start_ns'] + s['inclusive_ns'], -1) for s in spans])
    active = peak = covered = 0
    previous = None
    for at, delta in events:
        if previous is not None and active:
            covered += at - previous
        active += delta
        assert active >= 0
        peak = max(peak, active)
        previous = at
    assert active == 0
    return peak, covered


def summarize(path):
    data = json.loads(path.read_text())
    assert data['status'] == 'complete'
    spans = data['spans']
    bodies = [s for s in spans if s['stage'].startswith('ownership.parallel_body.')]
    frontiers = sorted([s for s in spans if s['stage'].startswith('ownership.dependency_frontier.')],
                       key=lambda s: s['start_ns'])
    requested = int(data['environment']['CORBO_OWNERSHIP_WORKERS'])
    rows = []
    previous_end = 0
    for frontier in frontiers:
        assert frontier['start_ns'] >= previous_end, 'Frontiers must have a barrier'
        previous_end = frontier['start_ns'] + frontier['inclusive_ns']
        children = [body for body in bodies if body['parent'] == frontier['id']]
        concurrency, covered = intervals(children)
        assert concurrency <= requested
        rows.append(dict(stage=frontier['stage'], bodies=len(children),
                         wall_seconds=frontier['inclusive_ns']/1e9,
                         maximum_body_concurrency=concurrency,
                         body_interval_union_seconds=covered/1e9,
                         sum_body_elapsed_seconds=sum(s['inclusive_ns'] for s in children)/1e9,
                         largest_body_seconds=max((s['inclusive_ns'] for s in children), default=0)/1e9))
    peak, _ = intervals(bodies)
    biggest = max(bodies, key=lambda body: body['inclusive_ns'])
    ownership = data['stages']['ownership']['inclusive_ns']/1e9
    return dict(source=str(path), requested_workers=requested,
                compiler=data['compiler'], collector=data['collector'],
                ownership_seconds=ownership,
                maximum_body_concurrency=peak, body_checks=len(bodies),
                frontiers=rows,
                largest_body=dict(stage=biggest['stage'], seconds=biggest['inclusive_ns']/1e9,
                                  ownership_share_percent=100*biggest['inclusive_ns']/1e9/ownership),
                note='Body durations include nested graph application and proof production. Worker elapsed sums overlap and are not root wall time or CPU time.')


if __name__ == '__main__':
    print(json.dumps(summarize(Path(sys.argv[1])), indent=2))
