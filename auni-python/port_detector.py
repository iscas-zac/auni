#!/usr/bin/env python3
"""Port detector for aunic.

Reads source files and detects port bindings and connections via AST + regex patterns.
Outputs graph_fragments JSON compatible with ExternalToolExecutor.

Usage: port_detector.py <source_file>
"""

import ast
import json
import re
import sys
import os

DETECTOR_VERSION = "0.1.0"

PORT_BIND_SUFFIXES_AST = [
    ".bind",
]

PORT_CONNECT_SUFFIXES_AST = [
    ".connect",
    ".connect_ex",
]

PORT_BIND_FULL_AST = [
    "app.run",
    "server.bind",
    "Flask.run",
    "uvicorn.run",
]

PORT_CONNECT_FULL_AST = [
    "requests.get",
    "requests.post",
    "requests.put",
    "requests.delete",
    "http.client.HTTPConnection",
    "http.client.HTTPSConnection",
    "urllib.request.urlopen",
]

BIND_PATTERNS_REGEX = [
    (r'\.bind\(\s*\(\s*["\']([^"\']+)["\']\s*,\s*(\d+)\s*\)', "port_bind"),
    (r'\.bind\(\s*["\']([^"\']+)["\']\s*,\s*(\d+)\s*\)', "port_bind"),
    (r'app\.run\([^)]*port\s*=\s*(\d+)', "port_bind"),
    (r'uvicorn\.run\([^)]*port\s*=\s*(\d+)', "port_bind"),
    (r'Flask\.run\([^)]*port\s*=\s*(\d+)', "port_bind"),
    (r'SERVER_PORT\s*=\s*(\d+)', "port_bind"),
    (r'BIND_PORT\s*=\s*(\d+)', "port_bind"),
    (r'PORT\s*=\s*(\d{4,5})', "port_bind"),
]

CONNECT_PATTERNS_REGEX = [
    (r'\.connect\(\s*\(\s*["\']([^"\']+)["\']\s*,\s*(\d+)\s*\)', "port_connect"),
    (r'\.connect\(\s*["\']([^"\']+)["\']\s*,\s*(\d+)\s*\)', "port_connect"),
    (r'requests\.\w+\(\s*["\']https?://[^"\':]+:(\d+)', "port_connect"),
    (r'http://[^"\':]+:(\d+)', "port_connect"),
    (r'https://[^"\':]+:(\d+)', "port_connect"),
    (r'CONNECT_PORT\s*=\s*(\d+)', "port_connect"),
    (r'TARGET_PORT\s*=\s*(\d+)', "port_connect"),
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


def _resolve_int(node, constants, self_attrs):
    if isinstance(node, ast.Constant) and isinstance(node.value, int):
        return node.value
    if isinstance(node, ast.Name):
        if node.id in constants and isinstance(constants[node.id], int):
            return constants[node.id]
    if isinstance(node, ast.Attribute):
        if isinstance(node.value, ast.Name) and node.value.id == "self":
            attr = node.attr
            if attr in self_attrs and isinstance(self_attrs[attr], int):
                return self_attrs[attr]
    return None


def _resolve_str(node, constants, self_attrs):
    if isinstance(node, ast.Constant) and isinstance(node.value, str):
        return node.value
    if isinstance(node, ast.Name):
        if node.id in constants and isinstance(constants[node.id], str):
            return constants[node.id]
    if isinstance(node, ast.Attribute):
        if isinstance(node.value, ast.Name) and node.value.id == "self":
            attr = node.attr
            if attr in self_attrs and isinstance(self_attrs[attr], str):
                return self_attrs[attr]
    return None


def _extract_port_from_bind_call(node, constants, self_attrs):
    for kw in node.keywords:
        if kw.arg == "port":
            return _resolve_int(kw.value, constants, self_attrs)
    if node.args:
        arg = node.args[0]
        if isinstance(arg, ast.Tuple) and len(arg.elts) >= 2:
            return _resolve_int(arg.elts[1], constants, self_attrs)
        if isinstance(arg, ast.Constant) and isinstance(arg.value, int):
            return arg.value
    return None


def _extract_host_from_bind_call(node, constants, self_attrs):
    if node.args:
        arg = node.args[0]
        if isinstance(arg, ast.Tuple) and len(arg.elts) >= 1:
            return _resolve_str(arg.elts[0], constants, self_attrs)
    return None


def _extract_host_port_from_connect_call(node, constants, self_attrs):
    if node.args:
        arg = node.args[0]
        if isinstance(arg, ast.Tuple) and len(arg.elts) >= 2:
            host = _resolve_str(arg.elts[0], constants, self_attrs)
            port = _resolve_int(arg.elts[1], constants, self_attrs)
            if host and port:
                return (host, port)
        if isinstance(arg, ast.Constant) and isinstance(arg.value, str):
            port = _port_from_url(arg.value)
            if port:
                return ("unknown", port)
    for kw in node.keywords:
        if kw.arg == "url" and isinstance(kw.value, ast.Constant):
            port = _port_from_url(kw.value.value)
            if port:
                return ("unknown", port)
    return None


def _port_from_url(url):
    m = re.search(r':(\d+)(?:/|$|\?)', url)
    if m:
        return int(m.group(1))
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


def _collect_module_constants(tree):
    constants = {}
    for node in ast.iter_child_nodes(tree):
        if isinstance(node, ast.Assign) and len(node.targets) == 1:
            if isinstance(node.targets[0], ast.Name):
                name = node.targets[0].id
                if isinstance(node.value, ast.Constant):
                    constants[name] = node.value.value
    return constants


def _collect_self_attrs_init(func_node, constants):
    self_attrs = {}
    defaults = func_node.args.defaults
    num_args = len(func_node.args.args)
    num_defaults = len(defaults)
    for i, arg in enumerate(func_node.args.args):
        if arg.arg == "self":
            continue
        default_idx = i - (num_args - num_defaults)
        if default_idx >= 0:
            default = defaults[default_idx]
            val = None
            if isinstance(default, ast.Constant):
                val = default.value
            elif isinstance(default, ast.Name) and default.id in constants:
                val = constants[default.id]
            if val is not None:
                self_attrs[arg.arg] = val

    for stmt in func_node.body:
        if isinstance(stmt, ast.Assign):
            for target in stmt.targets:
                if (isinstance(target, ast.Attribute)
                        and isinstance(target.value, ast.Name)
                        and target.value.id == "self"):
                    attr_name = target.attr
                    val = None
                    if isinstance(stmt.value, ast.Constant):
                        val = stmt.value.value
                    elif isinstance(stmt.value, ast.Name) and stmt.value.id in constants:
                        val = constants[stmt.value.id]
                    elif isinstance(stmt.value, ast.Name) and stmt.value.id in self_attrs:
                        val = self_attrs[stmt.value.id]
                    if val is not None:
                        self_attrs[attr_name] = val
    return self_attrs


class PortASTVisitor(ast.NodeVisitor):
    def __init__(self, source_file, module_constants):
        self.source_file = source_file
        self.module_constants = module_constants
        self.nodes = []
        self.edges = []
        self.current_class = None
        self.current_func_id = None
        self.self_attrs = {}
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
        old_attrs = self.self_attrs
        self.current_class = node.name
        self.self_attrs = {}

        for item in node.body:
            if isinstance(item, (ast.FunctionDef, ast.AsyncFunctionDef)):
                if item.name == "__init__":
                    self.self_attrs = _collect_self_attrs_init(item, self.module_constants)
                    break

        for item in node.body:
            self.visit(item)

        self.current_class = old_class
        self.self_attrs = old_attrs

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
        if not call_name:
            self.generic_visit(node)
            return

        is_bind = (call_name in PORT_BIND_FULL_AST
                   or any(call_name.endswith(s) for s in PORT_BIND_SUFFIXES_AST))
        is_connect = (call_name in PORT_CONNECT_FULL_AST
                      or any(call_name.endswith(s) for s in PORT_CONNECT_SUFFIXES_AST))

        if is_bind:
            port = _extract_port_from_bind_call(node, self.module_constants, self.self_attrs)
            if port and 1 <= port <= 65535:
                port_node_id = f"port:{port}"
                self._add_node(port_node_id, "port", str(port))
                self._add_edge(self.current_func_id, port_node_id, "port_bind")

        if is_connect:
            host_port = _extract_host_port_from_connect_call(node, self.module_constants, self.self_attrs)
            if host_port:
                _, port = host_port
                port_node_id = f"port:{port}"
                self._add_node(port_node_id, "port", str(port))
                self._add_edge(self.current_func_id, port_node_id, "port_connect")

        self.generic_visit(node)


def detect_ports_ast(content, source_file):
    try:
        tree = ast.parse(content, filename=source_file)
    except SyntaxError:
        return {"nodes": [], "edges": []}

    module_constants = _collect_module_constants(tree)
    visitor = PortASTVisitor(source_file, module_constants)
    visitor.visit(tree)
    return {"nodes": visitor.nodes, "edges": visitor.edges}


def detect_ports_regex(content, source_file):
    lines = content.split('\n')
    func_line_ranges = []
    current_func = None
    current_class = None
    brace_depth = 0

    for i, line in enumerate(lines):
        stripped = line.strip()
        m_class = re.match(r'class\s+(\w+)', stripped)
        m_func = re.match(r'def\s+(\w+)\s*\(', stripped)
        if m_class:
            current_class = m_class.group(1)
        if m_func:
            if current_func:
                func_line_ranges[-1]["end"] = i
            current_func = m_func.group(1)
            prefix = f"{current_class}." if current_class else ""
            func_line_ranges.append({"name": f"{prefix}{current_func}()", "start": i, "end": len(lines)})
        if not stripped and current_func and i > func_line_ranges[-1]["start"] + 1:
            if not lines[i-1].strip().startswith((' ', '\t')):
                func_line_ranges[-1]["end"] = i
                current_func = None

    nodes = []
    edges = []
    seen_nodes = set()
    seen_edges = set()

    for i, line in enumerate(lines):
        for pattern, rel_type in BIND_PATTERNS_REGEX:
            try:
                re_obj = re.compile(pattern)
            except re.error:
                continue
            for cap in re_obj.finditer(line):
                groups = cap.groups()
                port_str = groups[-1]
                try:
                    port = int(port_str)
                except ValueError:
                    continue
                if not (1 <= port <= 65535):
                    continue

                port_node_id = f"port:{port}"
                if port_node_id not in seen_nodes:
                    seen_nodes.add(port_node_id)
                    nodes.append({"id": port_node_id, "type": "port", "name": str(port), "source_file": source_file})

                for fr in func_line_ranges:
                    if fr["start"] <= i <= fr["end"]:
                        edge_key = (fr["name"], port_node_id, rel_type)
                        if edge_key not in seen_edges:
                            seen_edges.add(edge_key)
                            edges.append({"from": fr["name"], "to": port_node_id, "relation": rel_type, "confidence": "may"})

        for pattern, rel_type in CONNECT_PATTERNS_REGEX:
            try:
                re_obj = re.compile(pattern)
            except re.error:
                continue
            for cap in re_obj.finditer(line):
                groups = cap.groups()
                port_str = groups[-1]
                try:
                    port = int(port_str)
                except ValueError:
                    continue
                if not (1 <= port <= 65535):
                    continue

                port_node_id = f"port:{port}"
                if port_node_id not in seen_nodes:
                    seen_nodes.add(port_node_id)
                    nodes.append({"id": port_node_id, "type": "port", "name": str(port), "source_file": source_file})

                for fr in func_line_ranges:
                    if fr["start"] <= i <= fr["end"]:
                        edge_key = (fr["name"], port_node_id, rel_type)
                        if edge_key not in seen_edges:
                            seen_edges.add(edge_key)
                            edges.append({"from": fr["name"], "to": port_node_id, "relation": rel_type, "confidence": "may"})

    return {"nodes": nodes, "edges": edges}


def main():
    if len(sys.argv) < 2:
        print("Usage: port_detector.py <source_file>", file=sys.stderr)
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

    ast_result = detect_ports_ast(content, source_file)
    regex_result = detect_ports_regex(content, source_file)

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
