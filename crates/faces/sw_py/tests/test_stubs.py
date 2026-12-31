"""The stub `_scopewright.pyi` against the extension module, both ways, and the examples of the README."""

import ast
import re
import shutil
from pathlib import Path

import pytest

import scopewright as sw
from scopewright import _errors, _live, _scopewright, _units

PACKAGE = Path(__file__).parents[1]
STUB = ast.parse((PACKAGE / "python/scopewright/_scopewright.pyi").read_text(encoding="utf-8")).body
CLASSES = {node.name: node for node in STUB if isinstance(node, ast.ClassDef) and not node.name.startswith("_")}
BLOCKS = re.findall(r"^```python\n(.*?)^```", (PACKAGE / "README.md").read_text(encoding="utf-8"), re.M | re.S)
# test_live.py runs those that need the app
EXAMPLES = [block for block in BLOCKS if "sw.open(" in block]
# what every object has, whether the stub names it or not
OF_ALL = set(dir(object)) | {"__module__", "__doc__"}


def members(node):
    fields = {part.target.id for part in node.body if isinstance(part, ast.AnnAssign)}
    return fields | {part.name for part in node.body if isinstance(part, ast.FunctionDef)}


@pytest.mark.parametrize("name", CLASSES)
def test_the_stub_has_every_member(name):
    assert members(CLASSES[name]) - OF_ALL == set(vars(getattr(_scopewright, name))) - OF_ALL


@pytest.mark.parametrize("name", CLASSES)
def test_every_member_is_described(name):
    parts = [part for part in CLASSES[name].body if isinstance(part, ast.FunctionDef) and not part.name.startswith("__")]
    assert [part.name for part in parts if not ast.get_docstring(part)] == []


def test_the_stub_has_every_class_and_the_package_every_name():
    runtime = {name for name, value in vars(_scopewright).items() if isinstance(value, type) and not name.startswith("_")}
    assert runtime == set(CLASSES)
    told = {name for name, value in vars(_errors).items() if isinstance(value, type)}
    assert set(sw.__all__) == runtime | told | set(_units.__all__) | {"Bench", "live", "open", "record", "__version__"}


def test_the_stub_of_the_live_tracks_has_every_member():
    stub = next(node for node in STUB if isinstance(node, ast.ClassDef) and node.name == "_Tracks")
    assert members(stub) - OF_ALL == set(vars(_scopewright._Tracks)) - OF_ALL


def test_every_part_of_a_bench_is_described():
    parts = {name: part for name, part in vars(_live.Bench).items() if not name.startswith("_")}
    assert [name for name, part in parts.items() if not part.__doc__] == []
    assert _live.live.__doc__ and _live.record.__doc__


@pytest.mark.filterwarnings("default::scopewright.GapWarning")
@pytest.mark.parametrize("example", EXAMPLES, ids=["samples", "events", "overview"])
def test_the_examples_of_the_readme_run(example, made, tmp_path, monkeypatch):
    monkeypatch.setenv("MPLBACKEND", "Agg")
    shutil.copytree(made / "whole", tmp_path, dirs_exist_ok=True)
    monkeypatch.chdir(tmp_path)
    exec(compile(example.replace("bench.wwt", "made.wwt"), "README.md", "exec"), {})
