#!/usr/bin/env python3
"""Print the shell's surface: what each part talks to, outside its own code.

For each module, crate and plugin: the programs it runs, the D-Bus names it uses or
exports, the files and URLs it names, its GSettings schemas and its unsafe code.
Also the crate graph and the config keys. The output is sorted, one fact per line,
so `git diff` of it shows what a change adds or removes.

It reads the code with patterns, not a parser: it sees literals only. A command or a
path built at run time shows as "computed". Test code (after `#[cfg(test)]`) is skipped.

    scripts/surface.py > docs/surface.md
    scripts/surface.py path/to/other/checkout   # the surface of another tree
"""

import json
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(sys.argv[1] if len(sys.argv) > 1 else Path(__file__).resolve().parent.parent)
SKIP = ("crates/gallery/",)  # fake data for screenshots, not the shell

PROGRAM = [
    re.compile(r'cmd::(?:run|spawn|watch_lines|watch_lines_then|subprocess)\(&\["([^"]+)"'),
    re.compile(r'Command::new\("([^"]+)"'),
    re.compile(r'Subprocess::newv\(\s*&\[\s*"([^"]+)"'),
    re.compile(r'spawn_command_line_async\(\s*"([^ "]+)'),
    # An argv built before the call: `let argv = ["wtype", "-"]`.
    re.compile(r'\b\w*argv\b[^=;]*=\s*\[\s*"([^"]+)"'),
    re.compile(r'find_program_in_path\("([^"]+)"'),
    re.compile(r'const \w*(?:CLI|BIN|PROGRAM|CMD|EXE)\w*: &str = "([^"]+)"'),
]
COMPUTED = re.compile(r'Subprocess::newv\(\s*&(?!\[\s*")|Command::new\((?!")|spawn_command_line_async\(\s*&|spawn_async\(')
DOTTED = re.compile(r'"((?:org|net|com|dev|io|fi|ca)\.[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)+)"')
EXPORTS = re.compile(r"<interface name=['\"]([^'\"]+)")
OWNS = re.compile(r'own_name\([^"]*"([^"]+)"')
GSETTINGS = re.compile(r'Settings::new\("([^"]+)"')
PATH = re.compile(r'"(/(?:sys|proc|etc|run|dev|usr|var|tmp)/[^"]*)"')
URL = re.compile(r'"https?://([^/"{}:]+)')
WRITES = re.compile(r'fs::write|File::create|OpenOptions|replace_contents|set_contents|create_dir_all')
UNSAFE = re.compile(r'\bunsafe\b')
# Each plugin starts with the same unsafe entry point: not worth a line each.
PLUGIN_ENTRY = re.compile(r'#\[unsafe\(no_mangle\)\]|pub unsafe extern "C" fn peas_register_types|^\s*unsafe \{$')


def unit(rel: str) -> str:
    parts = rel.split("/")
    if rel.startswith("crates/modules/src/"):
        return "modules/" + parts[3].removesuffix(".rs")
    if parts[0] == "plugins":
        return "plugins/" + parts[1]
    return parts[1]


def scan() -> dict[str, set[str]]:
    facts: dict[str, set[str]] = defaultdict(set)
    unsafe: dict[str, int] = defaultdict(int)
    for f in sorted(ROOT.glob("*/**/*.rs")):
        rel = f.relative_to(ROOT).as_posix()
        if not rel.startswith(("crates/", "plugins/")) or rel.startswith(SKIP) or "/target/" in rel:
            continue
        u = unit(rel)
        for line in f.read_text().splitlines():
            if line.startswith("#[cfg(test)]"):
                break
            if line.lstrip().startswith("//"):
                continue
            for p in PROGRAM:
                for name in p.findall(line):
                    facts[u].add(f"runs `{name}`")
            if COMPUTED.search(line):
                facts[u].add("runs a computed command")
            settings = set(GSETTINGS.findall(line))
            facts[u] |= {f"gsettings `{s}`" for s in settings}
            facts[u] |= {f"exports D-Bus `{i}`" for i in EXPORTS.findall(line)}
            facts[u] |= {f"owns D-Bus name `{n}`" for n in OWNS.findall(line)}
            for name in DOTTED.findall(line):
                if name in settings or ".Error." in name or name.endswith("-symbolic") or name.startswith("dev.nirikara"):
                    continue
                # shortcut: GNOME's schemas are lowercase (org.gnome.desktop.x), its D-Bus names are not.
                # A schema of another vendor shows as D-Bus. Look for the reading code if that gets noisy.
                facts[u].add(f"opens app `{name}`" if name.endswith(".desktop")
                             else f"gsettings `{name}`" if re.match(r"org\.gnome\.[a-z]", name)
                             else f"D-Bus `{name}`")
            for p in PATH.findall(line):
                if not p.startswith("/dev/nirikara"):  # a D-Bus object path, not a device
                    facts[u].add(f"file `{p}`")
            facts[u] |= {f"URL host `{h}`" for h in URL.findall(line)}
            if WRITES.search(line):
                facts[u].add("writes files")
            if UNSAFE.search(line) and not PLUGIN_ENTRY.search(line):
                unsafe[u] += 1
    for u, n in unsafe.items():
        facts[u].add(f"unsafe: {n} lines")
    return facts


def node(name: str) -> str:
    """A Mermaid node id: it cannot hold "-"."""
    return name.removeprefix("nirikara-").replace("-", "_")


def crates() -> tuple[list[str], list[str]]:
    meta = json.loads(subprocess.run(["cargo", "metadata", "--no-deps", "--format-version", "1"],
                                     cwd=ROOT, check=True, capture_output=True, text=True).stdout)
    ours = {p["name"] for p in meta["packages"]}
    edges, lines = [], []
    for p in sorted(meta["packages"], key=lambda p: p["name"]):
        deps = sorted({d["name"] for d in p["dependencies"] if d["kind"] is None})
        edges += [f"  {node(p['name'])} --> {node(d)}" for d in deps if d in ours]
        external = [d for d in deps if d not in ours]
        lines.append(f"- `{p['name']}` uses " + (", ".join(f"`{d}`" for d in external) or "no outside crate"))
    return edges, lines


def config_keys() -> list[str]:
    """The keys of config.toml: the fields of Config, and one level below."""
    src = (ROOT / "crates/config/src/lib.rs").read_text()
    structs = {m[1]: re.findall(r"^    pub (\w+):\s*([\w:<>, ]+?),?$", m[2], re.M)
               for m in re.finditer(r"pub struct (\w+) \{(.*?)\n\}", src, re.S)}
    keys = []
    for field, ty in structs.get("Config", []):
        sub = structs.get(ty)
        keys += [f"- `{field}.{k}`" for k, _ in sub] if sub else [f"- `{field}`"]
    return keys


def main() -> None:
    edges, crate_lines = crates()
    out = ["# The shell's surface", "",
           "Made by `scripts/surface.py`. Do not edit: run the script.", "",
           "## Crates", "", "```mermaid", "graph LR", *sorted(edges), "```", "", *crate_lines, "",
           "## Config keys", "", *config_keys(), "", "## Parts", ""]
    for u, fs in sorted(scan().items()):
        if fs:
            out += [f"### {u}", "", *(f"- {x}" for x in sorted(fs)), ""]
    print("\n".join(out).rstrip())


if __name__ == "__main__":
    main()
