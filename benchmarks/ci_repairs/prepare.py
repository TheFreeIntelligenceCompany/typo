"""Prepare blind repository snapshots and a separate set of upstream test files."""
import argparse
import json
from pathlib import Path
import subprocess

CASES = [
    ("positions", "40741c4a", "testing/test_assertrewrite.py", "positions_are_preserved or test_assert or test_boolop", "Preserve the original source ranges (line and column start/end) in rewritten assertions so AST-aware debuggers can locate the original expressions. Keep existing assertion explanations working."),
    ("approx", "1b474e22", "testing/python/approx.py", "bool or scalar or sequence", "Fix pytest.approx so boolean values compare strictly when a boolean is expected, in scalar and structured comparisons. Preserve numeric tolerances and handling of other types."),
    ("fixtures", "d4892475", "testing/python/fixtures.py", "parameterized_fixture_caching or fixture_param", "Parameterized fixtures are recomputed when distinct parameter objects compare equal. Reuse the cached fixture for equal parameters. Support objects whose equality cannot be interpreted as a boolean; retain existing teardown behavior."),
    ("imports", "3d3ec572", "testing/test_pathlib.py", "ns_import_same_name_directory or import_path", "Fix importlib-mode collection when a directory contains a child directory with the same name. Namespace packages and their parent modules must be resolvable without adding the project to sys.path. Preserve existing import modes."),
]

def git(repo, *args):
    return subprocess.check_output(["git", "-C", repo, *args])

def prepare(repo, out):
    out.mkdir(parents=True, exist_ok=True)
    for name, rev, tests, selection, task in CASES:
        folder = out / name
        folder.mkdir(exist_ok=True)
        for label, spec in [('parent', rev+'^'), ('gold', rev)]:
            subprocess.run(['git','-C',repo,'archive','-o',str((folder/(label+'.tar')).resolve()),spec], check=True)
        (folder/'tests.py').write_bytes(git(repo,'show',rev+':'+tests))
        (folder/'case.json').write_text(json.dumps(dict(name=name, parent=git(repo,'rev-parse',rev+'^').decode().strip(), gold=git(repo,'rev-parse',rev).decode().strip(),tests=tests,selection=selection,task=task),indent=2)+'\n')

if __name__ == "__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('repo'); parser.add_argument('out', type=Path)
    args=parser.parse_args()
    prepare(args.repo,args.out)
