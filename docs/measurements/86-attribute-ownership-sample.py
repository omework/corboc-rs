#!/usr/bin/env python3
"""Attribute an existing demangled macOS sample tree without counting recursion twice.

Usage: python3 .../86-attribute-ownership-sample.py SAMPLE.demangled.txt
No compiler or compilation stage is executed. Percentages describe only the
sample window; they are not whole-stage timing estimates.
"""
import collections
import json
from pathlib import Path
import re
import sys


def summarize(path):
    nodes, stack = [], []
    started = False
    for line in path.read_text().splitlines():
        if 'DispatchQueue_1:' in line:
            started = True
            continue
        if not started:
            continue
        if line.startswith('Total number in stack'):
            break
        match = re.match(r'^([ +!:|]*)(\d+) (.+)  \(in ', line)
        if match is None:
            continue
        depth, count, name = len(match[1]), int(match[2]), match[3]
        while stack and stack[-1]['depth'] >= depth:
            stack.pop()
        node = dict(depth=depth, count=count, name=name, children=[],
                    parent=stack[-1] if stack else None)
        if stack:
            stack[-1]['children'].append(node)
        stack.append(node)
        nodes.append(node)
    roots = [node for node in nodes if node['parent'] is None]
    assert len(roots) == 1, 'Expected one main-thread call tree'
    total = roots[0]['count']
    families, nearest = collections.Counter(), collections.Counter()
    exclusive_total = 0
    for node in nodes:
        own = node['count'] - sum(child['count'] for child in node['children'])
        assert own >= 0, 'Invalid call-tree indentation/counts'
        exclusive_total += own
        if own == 0:
            continue
        ancestors, parent = [], node
        while parent is not None:
            ancestors.append(parent['name'])
            parent = parent['parent']
        if any(name.startswith('<corboc_rs::ownership::evolving::publication::EvolvingResourcePublisher>')
               for name in ancestors):
            families['resource_publication'] += own
        if any(name.startswith('<corboc_rs::ownership::guard::ConditionalFact')
               and '>::guarded_values' in name for name in ancestors):
            families['guarded_values_queries'] += own
        closest = next((name for name in ancestors if name.startswith(
            ('<corboc_rs::ownership::', 'corboc_rs::ownership::'))), 'other')
        nearest[closest] += own
    assert exclusive_total == total == sum(nearest.values())
    return dict(source=str(path), main_thread_samples=total,
                method='Exclusive node weights are inclusive samples minus immediate children; sum verifies the main-thread root. Family membership counts each sample once, even with recursion. Different families overlap and must not be added. Actual method prefixes exclude generic caller-type names.',
                family_memberships={name:dict(samples=count, percent=100*count/total)
                                    for name,count in families.items()},
                nearest_ownership_frames=[dict(frame=name,samples=count)
                                          for name,count in nearest.most_common(20)])


if __name__ == '__main__':
    print(json.dumps(summarize(Path(sys.argv[1])), indent=2))
