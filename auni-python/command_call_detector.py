#!/usr/bin/env python3
"""Command call detector for aunic.

Reads source files and detects command-line invocations via AST + regex patterns.
Outputs graph_fragments JSON compatible with ExternalToolExecutor.

Usage: command_call_detector.py <source_file>
"""

import ast
import json
import re
import sys
import os

DETECTOR_VERSION = "0.1.0"

COMMAND_CALL_PATTERNS_AST = [
    "subprocess.run",
    "subprocess.call",
    "subprocess.Popen",
    "subprocess.check_output",
    "subprocess.check_call",
    "os.system",
    "os.popen",
    "os.execvp",
    "os.execv",
]

COMMAND_CALL_PATTERNS_REGEX = [
    (r'subprocess\.run\(\s*["\'](.+?)["\']', "subprocess.run"),
    (r'subprocess\.call\(\s*["\'](.+?)["\']', "subprocess.call"),
    (r'subprocess\.Popen\(\s*["\'](.+?)["\']', "subprocess.Popen"),
    (r'os\.system\(\s*["\'](.+?)["\']', "os.system"),
    (r'os\.popen\(\s*["\'](.+?)["\']', "os.popen"),
    (r'Process\(\s*\[?["\'](\S+?)["\']', "Process"),
    (r'process\.run\(\s*["\'](\S+?)["\']', "process.run"),
]


def _get_call_name(node):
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
        return ".".join(parts)
    return None


def _extract_first_string_arg(node):
    if node.args:
        arg = node.args[0]
        if isinstance(arg, ast.Constant) and isinstance(arg.value, str):
            return arg.value
        if isinstance(arg, ast.List) and arg.elts:
            first = arg.elts[0]
            if isinstance(first, ast.Constant) and isinstance(first.value, str):
                return first.value
    for kw in node.keywords:
        if kw.arg == "args" and isinstance(kw.value, ast.List) and kw.value.elts:
            first = kw.value.elts[0]
            if isinstance(first, ast.Constant) and isinstance(first.value, str):
                return first.value
        if kw.arg == "command" and isinstance(kw.value, ast.Constant):
            if isinstance(kw.value.value, str):
                return kw.value.value
            if isinstance(kw.value.value, list) and kw.value.value:
                return str(kw.value.value[0])
    return None


def _make_func_sig(func, class_name=None):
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


class CommandCallASTVisitor(ast.NodeVisitor):
    def __init__(self, source_file):
        self.source_file = source_file
        self.nodes = []
        self.edges = []
        self.current_class = None
        self.current_func_id = None
        self._seen_nodes = set()
        self._seen_edges = set()

    def _add_node(self, node_id, node_type, name, **extra):
        if node_id not in self._seen_nodes:
            self._seen_nodes.add(node_id)
            entry = {"id": node_id, "type": node_type, "name": name, "source_file": self.source_file}
            entry.update(extra)
            self.nodes.append(entry)

    def _add_edge(self, from_id, to_id, relation, confidence="may"):
        key = (from_id, to_id, relation)
        if key not in self._seen_edges:
            self._seen_edges.add(key)
            self.edges.append({"from": from_id, "to": to_id, "relation": relation, "confidence": confidence})

    def visit_ClassDef(self, node):
        old_class = self.current_class
        self.current_class = node.name
        for item in node.body:
            self.visit(item)
        self.current_class = old_class

    def visit_FunctionDef(self, node):
        old_func = self.current_func_id
        sig = _make_func_sig(node, self.current_class)
        self.current_func_id = sig
        for child in node.body:
            self.visit(child)
        self.current_func_id = old_func

    visit_AsyncFunctionDef = visit_FunctionDef

    def visit_Call(self, node):
        if self.current_func_id is None:
            self.generic_visit(node)
            return

        call_name = _get_call_name(node)
        if call_name in COMMAND_CALL_PATTERNS_AST:
            command_str = _extract_first_string_arg(node)
            if command_str:
                self._process_command(command_str)

        self.generic_visit(node)

    def _process_command(self, command_str):
        cmd_parts = command_str.split()
        if not cmd_parts:
            return

        cmd_name = cmd_parts[0].strip('"').strip("'")
        cmd_node_id = f"cmd:{cmd_name}"
        self._add_node(cmd_node_id, "command", cmd_name)
        self._add_edge(self.current_func_id, cmd_node_id, "command_call")

        for part in cmd_parts[1:]:
            part = part.strip('"').strip("'").rstrip(",)")
            if part.endswith(".py") or part.endswith(".sh") or "/" in part:
                path_node_id = f"path:{part}"
                self._add_node(path_node_id, "file_path", part)
                self._add_edge(cmd_node_id, path_node_id, "command_call")


def detect_command_calls_ast(content, source_file):
    try:
        tree = ast.parse(content, filename=source_file)
    except SyntaxError:
        return {"nodes": [], "edges": []}

    visitor = CommandCallASTVisitor(source_file)
    visitor.visit(tree)
    return {"nodes": visitor.nodes, "edges": visitor.edges}


def detect_command_calls_regex(content, source_file):
    nodes = []
    edges = []
    seen_nodes = set()
    seen_edges = set()

    for pattern, tool in COMMAND_CALL_PATTERNS_REGEX:
        try:
            re_obj = re.compile(pattern)
        except re.error:
            continue

        for cap in re_obj.finditer(content):
            command_str = cap.group(1)
            cmd_parts = command_str.split()
            if not cmd_parts:
                continue

            cmd_name = cmd_parts[0].strip('"').strip("'")
            cmd_node_id = f"cmd:{cmd_name}"
            if cmd_node_id not in seen_nodes:
                seen_nodes.add(cmd_node_id)
                nodes.append({"id": cmd_node_id, "type": "command", "name": cmd_name, "source_file": source_file})

            for part in cmd_parts[1:]:
                part = part.strip('"').strip("'").rstrip(",)")
                if part.endswith(".py") or part.endswith(".sh") or "/" in part:
                    path_node_id = f"path:{part}"
                    if path_node_id not in seen_nodes:
                        seen_nodes.add(path_node_id)
                        nodes.append({"id": path_node_id, "type": "file_path", "name": part, "source_file": source_file})

    return {"nodes": nodes, "edges": edges}


def main():
    if len(sys.argv) < 2:
        print("Usage: command_call_detector.py <source_file>", file=sys.stderr)
        sys.exit(1)

    if sys.argv[1] == "--version":
        print(json.dumps({"worker_version": DETECTOR_VERSION}))
        sys.exit(0)

    source_file = None
    for arg in sys.argv[1:]:
        if not arg.startswith("-"):
            source_file = arg
            break

    if not source_file:
        print("ERROR: No source file specified", file=sys.stderr)
        sys.exit(1)

    if not os.path.exists(source_file):
        print(json.dumps({"nodes": [], "edges": []}))
        sys.exit(0)

    with open(source_file, "r", encoding="utf-8", errors="replace") as f:
        content = f.read()

    ast_result = detect_command_calls_ast(content, source_file)
    regex_result = detect_command_calls_regex(content, source_file)

    seen_nodes = set(n["id"] for n in ast_result["nodes"])
    all_nodes = ast_result["nodes"]
    for n in regex_result["nodes"]:
        if n["id"] not in seen_nodes:
            seen_nodes.add(n["id"])
            all_nodes.append(n)

    seen_edges = set((e["from"], e["to"], e["relation"]) for e in ast_result["edges"])
    all_edges = ast_result["edges"]
    for e in regex_result["edges"]:
        key = (e["from"], e["to"], e["relation"])
        if key not in seen_edges:
            seen_edges.add(key)
            all_edges.append(e)

    print(json.dumps({"nodes": all_nodes, "edges": all_edges}))


if __name__ == "__main__":
    main()
