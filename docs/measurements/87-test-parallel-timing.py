#!/usr/bin/env python3
"""Finite trace regressions for serial/parallel compiler timing accounting."""
import importlib.util
import json
from pathlib import Path
import unittest

folder = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('stage_timings', folder / '80-time-hex-stages.py')
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)

def begin(i, parent, stage, at):
    return f'corboc-timing\tbegin\t{i}\t{parent}\t{stage}\t{at}'

def end(i, duration):
    return f'corboc-timing\tend\t{i}\t{duration}'

class ParallelTimingTests(unittest.TestCase):
    def test_overlapping_workers_use_union_for_parent_wall_time(self):
        trace = '\n'.join([
            begin(1, 0, 'compilation', 0), begin(2, 1, 'ownership', 100),
            begin(3, 2, 'ownership.level.1', 150),
            begin(4, 3, 'worker.a', 200), begin(5, 3, 'worker.b', 250),
            end(4, 400), end(5, 450), end(3, 650), end(2, 800), end(1, 1000),
        ])
        spans, stages = module.parse_timings(trace)
        level = next(row for row in spans if row['id'] == 3)
        self.assertEqual(level['self_ns'], 150)
        self.assertEqual(level['overlap_ns'], 350)
        self.assertEqual(stages['compilation']['inclusive_ns'], 1000)
        self.assertEqual(sum(row['self_ns'] for row in spans), 1350)

    def test_all_prior_serial_profile_self_times_remain_identical(self):
        saved = json.loads((folder / '86-full-hex-terminal-query-stage-times.json').read_text())
        spans, grouped = module.parse_timings((folder / '86-full-hex-terminal-query-stage-times.stderr.log').read_text())
        self.assertEqual(grouped, saved['stages'])
        self.assertEqual([(s['id'], s['self_ns']) for s in spans],
                         [(s['id'], s['self_ns']) for s in saved['spans']])
        self.assertTrue(all(s['overlap_ns'] == 0 for s in spans))

    def test_parent_cannot_finish_before_its_worker(self):
        with self.assertRaises(AssertionError):
            module.parse_timings('\n'.join([begin(1, 0, 'compilation', 0),
                begin(2, 1, 'worker', 1), end(1, 10), end(2, 2)]))

    def test_detached_worker_is_rejected(self):
        with self.assertRaises(AssertionError):
            module.parse_timings('\n'.join([begin(1, 0, 'compilation', 0),
                begin(2, 0, 'worker', 1), end(2, 2), end(1, 10)]))

    def test_foreign_parent_or_incomplete_worker_is_rejected(self):
        for trace in [
            [begin(1, 0, 'compilation', 0), begin(2, 99, 'worker', 1)],
            [begin(1, 0, 'compilation', 0), begin(2, 1, 'worker', 1)],
        ]:
            with self.assertRaises(AssertionError): module.parse_timings('\n'.join(trace))

if __name__ == '__main__':
    unittest.main()
