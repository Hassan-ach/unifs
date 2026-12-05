#!/usr/bin/env python3
"""Inserts a verified direct-dependency Mermaid graph into every crate page.

Reads the workspace Cargo.toml files, so the graph matches the manifests.
The block is idempotent: a second run replaces the previous block.
"""
import glob
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MARK = "<!-- dependency-graph -->"
START = "## Dependency graph"


def parse_manifest(path):
    name = None
    deps = []
    optional = set()
    section = None
    for raw in open(path, encoding="utf-8"):
        line = raw.strip()
        if line.startswith("["):
            section = line
            continue
        if section != "[dependencies]":
            continue
        m = re.match(r'^([A-Za-z0-9_-]+)\s*=\s*\{([^}]*)\}', line)
        if not m:
            m2 = re.match(r'^([A-Za-z0-9_-]+)\s*=\s*"', line)
            if m2:
                deps.append(m2.group(1))
            continue
        dep, body = m.group(1), m.group(2)
        if "path" not in body:
            continue
        deps.append(dep)
        if "optional = true" in body:
            optional.add(dep)
    pkg = os.path.basename(os.path.dirname(path))
    return pkg, deps, optional


def main():
    manifests = {}
    for path in glob.glob(os.path.join(ROOT, "crates", "*", "Cargo.toml")):
        pkg, deps, optional = parse_manifest(path)
        manifests[pkg] = {"deps": deps, "optional": optional}
    workspace = set(manifests)
    for info in manifests.values():
        info["deps"] = [d for d in info["deps"] if d in workspace]
        info["optional"] = {d for d in info["optional"] if d in workspace}

    for pkg, info in manifests.items():
        dependents = []
        for other, other_info in manifests.items():
            if other == pkg:
                continue
            if pkg in other_info["deps"]:
                dependents.append((other, pkg in other_info["optional"]))

        nodes = set(info["deps"]) | {pkg} | {d for d, _ in dependents}
        node = lambda n: n.replace("-", "_")

        lines = ["flowchart LR"]
        if len(nodes) > 12:
            # Grouped view for hub crates. Individual edges are listed in the
            # manifest and in each dependent's own page.
            groups = {}
            for d in info["deps"]:
                groups.setdefault("dependencies", []).append(d)
            if groups:
                lines.append(
                    '    DEPS["workspace dependencies: %s"] --> %s'
                    % (", ".join(sorted(info["deps"])), node(pkg))
                )
            if dependents:
                names = ", ".join(sorted(d for d, _ in dependents))
                optional = [d for d, opt in dependents if opt]
                suffix = (" (optional: %s)" % ", ".join(sorted(optional))) if optional else ""
                lines.append(
                    '    %s --> USERS["workspace dependents: %s%s"]'
                    % (node(pkg), names, suffix)
                )
        else:
            for d in sorted(info["deps"]):
                arrow = "-.->" if d in info["optional"] else "-->"
                lines.append("    %s %s %s" % (node(d), arrow, node(pkg)))
            for d, opt in sorted(dependents):
                arrow = "-.->" if opt else "-->"
                lines.append("    %s %s %s" % (node(pkg), arrow, node(d)))

        labels = "\n".join(
            '    %s["%s"]' % (node(n), n) for n in sorted(nodes) if len(nodes) <= 12
        )
        block = "%s\n\n## Dependency graph\n\n%s\n\n```mermaid\n%s\n%s\n```\n\n" % (
            MARK,
            "Direct workspace dependencies and dependents, read from the Cargo manifests.",
            "\n".join(lines),
            labels,
        )

        page = os.path.join(ROOT, "docs", "src", "crates", pkg + ".md")
        if not os.path.exists(page):
            print("missing page:", page)
            continue
        text = open(page, encoding="utf-8").read()
        # Remove any earlier generated block: marker (if present), heading,
        # prose and one fence.
        text = re.sub(
            r"(?:" + re.escape(MARK) + r"\s*)?## Dependency graph\s*.*?```mermaid.*?```\s*",
            "",
            text,
            flags=re.S,
        )
        m = re.search(r"^## (?:[0-9]+\.\s*)?Position in the workspace\s*$", text, re.M)
        if not m:
            print("no position section:", page)
            continue
        nxt = re.search(r"^## ", text[m.end():], re.M)
        insert_at = m.end() + (nxt.start() if nxt else len(text) - m.end())
        # Ensure block is placed before the next heading, with blank lines.
        text = text[:insert_at].rstrip() + "\n\n" + block + text[insert_at:].lstrip("\n")
        open(page, "w", encoding="utf-8").write(text)
        print("updated", pkg, "nodes", len(nodes))


if __name__ == "__main__":
    sys.exit(main())
