#!/usr/bin/env python3
"""auni-python-worker: Python source code analyzer for aunic.

Outputs graph_fragments JSON compatible with ExternalToolExecutor.
Parses Python source files to extract:
- Function/method definitions as nodes
- Call relationships as edges
"""

import ast
import json
import sys
import os
from typing import Optional

WORKER_VERSION = "0.1.0"


def escape_json(s: str) -> str:
    return s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n").replace("\r", "\\r").replace("\t", "\\t")


class PythonAnalyzer(ast.NodeVisitor):
    def __init__(self, source_file: str):
        self.source_file = source_file
        self.nodes = []
        self.edges = []
        self.current_class = None
        self.current_func = None
        self.current_func_id = None
        self._func_counter = 0

    def _make_func_id(self, name: str, class_name: Optional[str] = None) -> str:
        if class_name:
            return f"{class_name}.{name}"
        return name

    def _make_func_sig(self, func: ast.FunctionDef, class_name: Optional[str] = None) -> str:
        args = []
        for arg in func.args.args:
            arg_str = arg.arg
            if arg.annotation:
                try:
                    arg_str += ":" + ast.unparse(arg.annotation)
                except Exception:
                    pass
            args.append(arg_str)

        ret = ""
        if func.returns:
            try:
                ret = ":" + ast.unparse(func.returns)
            except Exception:
                pass

        prefix = f"{class_name}." if class_name else ""
        return f"{prefix}{func.name}({','.join(args)}){ret}"

    def visit_ClassDef(self, node: ast.ClassDef):
        old_class = self.current_class
        self.current_class = node.name

        self.nodes.append({
            "id": node.name,
            "type": "class",
            "name": node.name,
            "source_file": self.source_file,
        })

        for item in node.body:
            self.visit(item)

        self.current_class = old_class

    def visit_FunctionDef(self, node: ast.FunctionDef):
        old_func = self.current_func
        old_func_id = self.current_func_id

        sig = self._make_func_sig(node, self.current_class)
        func_id = self._make_func_id(node.name, self.current_class)
        node_type = "method" if self.current_class else "function"

        self.current_func = func_id
        self.current_func_id = sig

        self.nodes.append({
            "id": sig,
            "type": node_type,
            "name": node.name,
            "source_file": self.source_file,
        })

        if self.current_class:
            self.edges.append({
                "from": self.current_class,
                "to": sig,
                "relation": "contains",
                "confidence": "accurate",
            })

        for arg in node.args.args:
            if arg.arg == "self":
                continue
            try:
                arg_type = ast.unparse(arg.annotation) if arg.annotation else "Any"
            except Exception:
                arg_type = "Any"
            param_id = f"{sig}#{arg.arg}:{arg_type}"
            self.nodes.append({
                "id": param_id,
                "type": "parameter",
                "name": arg.arg,
            })
            self.edges.append({
                "from": sig,
                "to": param_id,
                "relation": "parameter_to",
                "confidence": "accurate",
            })

        for child in node.body:
            self.visit(child)

        self.current_func = old_func
        self.current_func_id = old_func_id

    visit_AsyncFunctionDef = visit_FunctionDef

    def visit_Call(self, node: ast.Call):
        if self.current_func_id is None:
            self.generic_visit(node)
            return

        callee = self._get_call_name(node)
        if callee:
            self.edges.append({
                "from": self.current_func_id,
                "to": callee,
                "relation": "calls",
                "confidence": "may",
            })

        self.generic_visit(node)

    def _get_call_name(self, node: ast.Call) -> Optional[str]:
        if isinstance(node.func, ast.Name):
            return node.func.id
        elif isinstance(node.func, ast.Attribute):
            parts = []
            current = node.func
            while isinstance(current, ast.Attribute):
                parts.append(current.attr)
                current = current.value
            if isinstance(current, ast.Name):
                parts.append(current.id)
            parts.reverse()
            name = ".".join(parts)
            if self.current_class and parts and parts[-1] != self.current_class:
                if len(parts) >= 2 and parts[-2] == "self":
                    name = f"{self.current_class}.{parts[-1]}"
            return name
        return None



def analyze_file(filepath: str) -> dict:
    with open(filepath, "r", encoding="utf-8", errors="replace") as f:
        source = f.read()

    try:
        tree = ast.parse(source, filename=filepath)
    except SyntaxError as e:
        print(f"WARN: Failed to parse {filepath}: {e}", file=sys.stderr)
        return {"nodes": [], "edges": []}

    analyzer = PythonAnalyzer(filepath)
    analyzer.visit(tree)
    return {"nodes": analyzer.nodes, "edges": analyzer.edges}


def main():
    if len(sys.argv) < 2:
        print("Usage: auni-python-worker [options] <source_file>", file=sys.stderr)
        print("Options:", file=sys.stderr)
        print("  --version    Print version info as JSON and exit", file=sys.stderr)
        sys.exit(1)

    if sys.argv[1] == "--version":
        print(json.dumps({"worker_version": WORKER_VERSION, "python_version": sys.version.split()[0]}))
        sys.exit(0)

    source_file = None
    for arg in sys.argv[1:]:
        if not arg.startswith("-"):
            source_file = arg
            break

    if not source_file:
        print("ERROR: No source file specified", file=sys.stderr)
        sys.exit(1)

    result = analyze_file(source_file)
    print(json.dumps(result))


if __name__ == "__main__":
    main()
