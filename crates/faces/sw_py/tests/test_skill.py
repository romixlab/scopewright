"""The Python programs of `examples/` that the skill for agents shows (AI-46), run whole."""

import re
import runpy
import subprocess
import sys

from conftest import WORKSPACE

EXAMPLES = WORKSPACE / "examples"


def test_each_program_of_the_skill_is_tested_here():
    text = (WORKSPACE / "skills/scopewright/references/python.md").read_text(encoding="utf-8")
    assert re.findall(r"^<!-- text:from example (\S+) -->$", text, re.M) == ["read_project.py", "supply_log.py"]


def test_a_project_is_read(made):
    command = [sys.executable, EXAMPLES / "read_project.py", made / "whole" / "made.wwt"]
    lines = subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True, encoding="utf-8").stdout.splitlines()
    assert "first.csv" in lines
    assert any(re.fullmatch(r"  ADC Level: \d+ samples, \S+ to \S+, mean \S+ ?", line) for line in lines), lines
    assert any(line.startswith("  ADC: not recorded for ") for line in lines), lines
    assert any(line.startswith("  CAN: 21 events with start, duration, ") for line in lines), lines


def test_a_log_with_verdicts_reaches_the_app(app, monkeypatch, capsys):
    monkeypatch.setattr(sys, "argv", ["supply_log.py"])
    runpy.run_path(str(EXAMPLES / "supply_log.py"), run_name="__main__")
    assert [line.split()[0] for line in capsys.readouterr().out.splitlines()] == ["PASS"] * 3
    assert app.numbers("setpoint") == [1.8, 3.3, 5.0]
    assert {"rail", "verdict"} <= set(app.tracks())
