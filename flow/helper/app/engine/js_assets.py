"""Loader for the in-page JavaScript in app/engine/js/. Each file is a single
JS function expression (possibly async, possibly destructuring one argument
object) passed to page.evaluate()/evaluate_handle().

Files may pull in a shared partial with a line of the form

    // #include _scroller

which is replaced by the text of app/engine/js/_scroller.js. Partials are
named with a leading underscore and are statements inlined inside the
including function's body - not standalone evaluatables. Flow-sensitive logic
(which element scrolls, how a tile is matched, how an error tile is read) lives
in ONE partial instead of being copied into many files.
"""
import re
from functools import lru_cache
from pathlib import Path

JS_DIR = Path(__file__).resolve().parent / "js"

_INCLUDE = re.compile(r"^([ \t]*)//[ \t]*#include[ \t]+([A-Za-z0-9_]+)[ \t]*$", re.M)


def _read(name: str) -> str:
    return (JS_DIR / f"{name}.js").read_text(encoding="utf-8")


def _expand(name: str, seen: tuple) -> str:
    if name in seen:
        raise ValueError(f"Circular JS include: {' -> '.join(seen + (name,))}")
    src = _read(name)

    def sub(m):
        indent, dep = m.group(1), m.group(2)
        body = _expand(dep, seen + (name,))
        return "\n".join(indent + line if line.strip() else line
                         for line in body.splitlines())

    return _INCLUDE.sub(sub, src)


@lru_cache(maxsize=None)
def js(name: str) -> str:
    return _expand(name, ())
