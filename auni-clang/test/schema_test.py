#!/usr/bin/env python3
"""单元测试：验证 auni-clang-worker 的 JSON 输出符合 SCHEMA.md 文档。

每个测试用例构造一段 C 源码，调用 clang_worker 分析，
然后检查 JSON 输出中是否包含预期的节点/边/属性。

运行方式：pixi run python auni-clang/test/schema_test.py

注意：JSON 模式现在与 gRPC 模式保持一致，都生成 variable 节点和
assigns/argument_to/returns_to/defined_at/use/bridge/points_to 边。
"""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT_DIR = Path(__file__).parent.resolve()
# Worker binary is at <repo>/auni-clang/build/auni-clang-worker;
# this test file is at <repo>/auni-clang/test/schema_test.py.
WORKER = SCRIPT_DIR.parent / "build" / "auni-clang-worker"


def run_worker(c_source: str, suffix: str = ".c") -> dict:
    """Run clang_worker on the given source and return parsed JSON.

    The suffix controls the language: '.c' for C, '.cpp' for C++.
    """
    with tempfile.NamedTemporaryFile(
        mode="w", suffix=suffix, delete=False, dir=SCRIPT_DIR.parent
    ) as f:
        f.write(c_source)
        src_path = f.name

    out_path = src_path.replace(suffix, ".json")
    try:
        subprocess.run(
            [str(WORKER), src_path, "-o", out_path],
            check=True,
            capture_output=True,
            text=True,
        )
        with open(out_path) as f:
            return json.load(f)
    finally:
        os.unlink(src_path)
        if os.path.exists(out_path):
            os.unlink(out_path)


def find_nodes(json_data: dict, node_type: str = None, **attrs) -> list:
    """Find nodes matching the given type and attribute key-value pairs.

    In the JSON output, all properties are top-level keys (not nested
    in an 'attributes' map like in protobuf).
    """
    results = []
    for node in json_data.get("nodes", []):
        if node_type and node.get("type") != node_type:
            continue
        match = True
        for k, v in attrs.items():
            if str(node.get(k, "")) != str(v):
                match = False
                break
        if match:
            results.append(node)
    return results


def find_edges(json_data: dict, relation: str, from_id: str = None, to_id: str = None) -> list:
    """Find edges matching the given criteria.

    In the JSON output, edge attributes (branch, condition) are top-level keys.
    """
    results = []
    for edge in json_data.get("edges", []):
        if edge.get("relation") != relation:
            continue
        if from_id and from_id not in edge.get("from", ""):
            continue
        if to_id and to_id not in edge.get("to", ""):
            continue
        results.append(edge)
    return results


class TestClangWorkerSchema(unittest.TestCase):
    """Tests verifying clang_worker JSON output matches SCHEMA.md."""

    # ── 1. 函数节点 ──────────────────────────────────────────────

    def test_function_node_basic(self):
        """A simple function should produce a 'function' node with name/return_type."""
        src = "int add(int a, int b) {\n    return a + b;\n}\n"
        data = run_worker(src)

        funcs = find_nodes(data, node_type="function")
        self.assertEqual(len(funcs), 1)
        func = funcs[0]
        self.assertEqual(func["name"], "add")
        self.assertEqual(func["return_type"], "int")
        self.assertIn("source_file", func)
        self.assertTrue(func["source_file"].endswith(".c"))

    def test_function_signature(self):
        """Function signature should be name(params):retType."""
        src = "int add(int a, int b) {\n    return a + b;\n}\n"
        data = run_worker(src)

        funcs = find_nodes(data, node_type="function")
        self.assertEqual(funcs[0]["id"], "add(int,int):int")

    def test_function_name_span(self):
        """Function node should have name_start/end_line/column (top-level in JSON)."""
        src = "int add(int a, int b) {\n    return a + b;\n}\n"
        data = run_worker(src)

        funcs = find_nodes(data, node_type="function")
        func = funcs[0]
        # "int add" on line 0 (0-indexed), "add" starts at col 4
        self.assertEqual(func["name_start_line"], 0)
        self.assertEqual(func["name_start_column"], 4)
        # name_end_column is exclusive: 4 + 3 = 7
        self.assertEqual(func["name_end_column"], 7)

    def test_function_start_line(self):
        """Function node should have start_line (0-indexed)."""
        src = "\n\nint add(int a, int b) {\n    return a + b;\n}\n"
        data = run_worker(src)

        funcs = find_nodes(data, node_type="function")
        self.assertEqual(funcs[0]["start_line"], 2)

    # ── 2. 参数节点 ──────────────────────────────────────────────

    def test_parameter_nodes(self):
        """Each function parameter should produce a parameter node."""
        src = "int add(int a, int b) {\n    return a + b;\n}\n"
        data = run_worker(src)

        params = find_nodes(data, node_type="parameter")
        self.assertEqual(len(params), 2)
        self.assertEqual(params[0]["name"], "a")
        self.assertEqual(params[1]["name"], "b")
        self.assertIn("int", params[0]["id"])

    def test_parameter_id_format(self):
        """Parameter node id should be <funcSig>#<idx>:<typeName>."""
        src = "int add(int a, int b) {\n    return a + b;\n}\n"
        data = run_worker(src)

        params = find_nodes(data, node_type="parameter")
        self.assertEqual(params[0]["id"], "add(int,int):int#0:int")
        self.assertEqual(params[1]["id"], "add(int,int):int#1:int")

    def test_parameter_to_edges(self):
        """Each parameter should have a parameter_to edge from the function."""
        src = "int add(int a, int b) {\n    return a + b;\n}\n"
        data = run_worker(src)

        edges = find_edges(data, relation="parameter_to")
        self.assertEqual(len(edges), 2)

    # ── 3. CFG 结构 ──────────────────────────────────────────────

    def test_cfg_entry_node(self):
        """Each function should have a cfg_entry node."""
        src = "int add(int a, int b) {\n    return a + b;\n}\n"
        data = run_worker(src)

        entries = find_nodes(data, node_type="cfg_entry")
        self.assertEqual(len(entries), 1)
        self.assertIn("entry_bb", entries[0])

    def test_basic_block_node(self):
        """Each function should have at least one basic_block node."""
        src = "int add(int a, int b) {\n    return a + b;\n}\n"
        data = run_worker(src)

        bbs = find_nodes(data, node_type="basic_block")
        self.assertGreaterEqual(len(bbs), 1)
        self.assertEqual(bbs[0]["label"], "entry")

    def test_contains_edges(self):
        """function→cfg_entry→basic_block→instruction edges should exist."""
        src = "int add(int a, int b) {\n    return a + b;\n}\n"
        data = run_worker(src)

        # function → cfg_entry
        self.assertGreaterEqual(
            len(find_edges(data, relation="contains", from_id="add(int,int):int")), 1
        )
        # cfg_entry → basic_block
        self.assertGreaterEqual(
            len(find_edges(data, relation="contains", from_id="cfg_entry")), 1
        )

    # ── 4. 指令节点 ──────────────────────────────────────────────

    def test_return_instruction(self):
        """A return statement should produce a 'return' instruction."""
        src = "int add(int a, int b) {\n    return a + b;\n}\n"
        data = run_worker(src)

        instrs = find_nodes(data, node_type="instruction")
        return_instrs = [n for n in instrs if n["kind"] == "return"]
        self.assertEqual(len(return_instrs), 1)
        self.assertIn("return", return_instrs[0]["text"])

    def test_instruction_location(self):
        """Instructions should have start/end line/column (top-level in JSON)."""
        src = "int add(int a, int b) {\n    return a + b;\n}\n"
        data = run_worker(src)

        instrs = find_nodes(data, node_type="instruction")
        instr = instrs[0]
        # return is on line 1 (0-indexed), starts at col 4
        self.assertEqual(instr["start_line"], 1)
        self.assertEqual(instr["start_column"], 4)
        self.assertIn("end_line", instr)
        self.assertIn("end_column", instr)

    def test_instruction_has_offset(self):
        """JSON output should include start_offset/end_offset (gRPC doesn't)."""
        src = "int add(int a, int b) {\n    return a + b;\n}\n"
        data = run_worker(src)

        instrs = find_nodes(data, node_type="instruction")
        instr = instrs[0]
        self.assertIn("start_offset", instr)
        self.assertIn("end_offset", instr)

    def test_call_instruction(self):
        """A call expression should appear somewhere in the instructions.

        Note: in JSON mode, calls inside var declarations are merged into
        a single 'assign' instruction (e.g. 'int y = helper(42)'). Only
        the gRPC mode separates them into 'call' + 'assign' instructions.
        So we just verify the call text appears.
        """
        src = """
int helper(int x) { return x; }
int main() {
    int y = helper(42);
    return y;
}
"""
        data = run_worker(src)

        instrs = find_nodes(data, node_type="instruction")
        all_text = " ".join(n.get("text", "") for n in instrs)
        self.assertIn("helper", all_text)

    def test_assign_instruction(self):
        """A variable declaration with initializer should produce an 'assign' instruction.

        Note: in JSON mode, 'assigned_var' is NOT emitted (only in gRPC mode).
        We only verify the kind and the text content.
        """
        src = """
int main() {
    int x = 42;
    return x;
}
"""
        data = run_worker(src)

        instrs = find_nodes(data, node_type="instruction")
        assign_instrs = [n for n in instrs if n["kind"] == "assign"]
        self.assertGreaterEqual(len(assign_instrs), 1)
        self.assertIn("x", assign_instrs[0]["text"])

    # ── 5. 控制流 ────────────────────────────────────────────────

    def test_if_statement_control_flow(self):
        """An if/else should produce branch control_flow edges."""
        src = """
int m(int x) {
    if (x > 0) {
        return 1;
    } else {
        return 2;
    }
}
"""
        data = run_worker(src)

        cf_edges = find_edges(data, relation="control_flow")
        branch_edges = [
            e for e in cf_edges
            if e.get("branch") in ("true", "false")
        ]
        self.assertGreaterEqual(len(branch_edges), 2)

    def test_if_condition_text(self):
        """The if condition should appear in the control_flow edge (top-level)."""
        src = """
int m(int x) {
    if (x > 0) {
        return 1;
    }
    return 0;
}
"""
        data = run_worker(src)

        cf_edges = find_edges(data, relation="control_flow")
        conditions = [
            e.get("condition", "") for e in cf_edges if "condition" in e
        ]
        self.assertTrue(any("x > 0" in c for c in conditions))

    def test_unconditional_jump(self):
        """Fall-through edges should have branch='unconditional'."""
        src = """
int m(int x) {
    int s = 0;
    for (int i = 0; i < x; i++) {
        s += i;
    }
    return s;
}
"""
        data = run_worker(src)

        cf_edges = find_edges(data, relation="control_flow")
        unconditional = [
            e for e in cf_edges if e.get("branch") == "unconditional"
        ]
        self.assertGreaterEqual(len(unconditional), 1)

    # ── 6. void 函数 ─────────────────────────────────────────────

    def test_void_function(self):
        """A void function should have return_type 'void'."""
        src = """
void print_hello() {
    return;
}
"""
        data = run_worker(src)
        funcs = find_nodes(data, node_type="function")
        self.assertEqual(funcs[0]["return_type"], "void")

    # ── 7. 多函数 ────────────────────────────────────────────────

    def test_multiple_functions(self):
        """Multiple functions in one file should each produce nodes."""
        src = """
int add(int a, int b) { return a + b; }
int sub(int a, int b) { return a - b; }
"""
        data = run_worker(src)
        funcs = find_nodes(data, node_type="function")
        self.assertEqual(len(funcs), 2)
        names = {f["name"] for f in funcs}
        self.assertEqual(names, {"add", "sub"})

    # ── 8. for 循环 ──────────────────────────────────────────────

    def test_for_loop_cfg(self):
        """A for loop should produce for_header/for_body/for_update/for_exit blocks."""
        src = """
int sum(int n) {
    int s = 0;
    for (int i = 0; i < n; i++) {
        s += i;
    }
    return s;
}
"""
        data = run_worker(src)

        bbs = find_nodes(data, node_type="basic_block")
        labels = {bb["label"] for bb in bbs}
        self.assertIn("for_header", labels)
        self.assertIn("for_body", labels)
        self.assertIn("for_update", labels)
        self.assertIn("for_exit", labels)

    # ── 9. while 循环 ────────────────────────────────────────────

    def test_while_loop_cfg(self):
        """A while loop should produce while_header/while_body/while_exit blocks."""
        src = """
int countdown(int n) {
    while (n > 0) {
        n--;
    }
    return n;
}
"""
        data = run_worker(src)

        bbs = find_nodes(data, node_type="basic_block")
        labels = {bb["label"] for bb in bbs}
        self.assertIn("while_header", labels)
        self.assertIn("while_body", labels)
        self.assertIn("while_exit", labels)

    # ── 10. 无参数函数 ───────────────────────────────────────────

    def test_no_parameter_function(self):
        """A function with no parameters should have no parameter nodes."""
        src = """
int answer() {
    return 42;
}
"""
        data = run_worker(src)
        params = find_nodes(data, node_type="parameter")
        self.assertEqual(len(params), 0)
        # Should still have parameter_to edges: 0
        edges = find_edges(data, relation="parameter_to")
        self.assertEqual(len(edges), 0)

    # ── 11. 变量节点与 span ──────────────────────────────────────

    def test_variable_node_with_span(self):
        """Local variables should produce variable nodes with name spans."""
        src = """
int m(int x) {
    int sum = x + 1;
    return sum;
}
"""
        data = run_worker(src)
        var_nodes = find_nodes(data, node_type="variable")
        # "sum" and "x" (x is a parameter, not a local var here)
        names = {v["name"] for v in var_nodes}
        self.assertIn("sum", names)
        # The sum variable should have start/end line/column
        sum_node = next(v for v in var_nodes if v["name"] == "sum")
        self.assertGreaterEqual(sum_node["start_line"], 0)
        self.assertGreaterEqual(sum_node["start_column"], 0)
        self.assertGreaterEqual(sum_node["end_line"], 0)
        self.assertGreaterEqual(sum_node["end_column"], 0)

    def test_variable_defined_at_edge(self):
        """Each variable should have a defined_at edge to its assign instr."""
        src = """
int m() {
    int s = 42;
    return s;
}
"""
        data = run_worker(src)
        defined_at = find_edges(data, relation="defined_at")
        self.assertGreaterEqual(len(defined_at), 1)
        # The from should be a variable node id
        self.assertTrue(any("#var:" in e["from"] for e in defined_at))

    def test_assigns_edge(self):
        """An assign instruction should have an assigns edge to a variable."""
        src = """
int m() {
    int s = 42;
    return s;
}
"""
        data = run_worker(src)
        assigns = find_edges(data, relation="assigns")
        self.assertGreaterEqual(len(assigns), 1)
        # The to should be a variable node id
        self.assertTrue(any("#var:" in e["to"] for e in assigns))

    def test_use_edge(self):
        """Variable references should produce use edges."""
        src = """
int m(int x) {
    int s = x + 1;
    return s;
}
"""
        data = run_worker(src)
        use_edges = find_edges(data, relation="use")
        # "x" is used in "x + 1"; "s" is used in "return s"
        self.assertGreaterEqual(len(use_edges), 1)
        self.assertTrue(any("#var:" in e["from"] for e in use_edges))

    # ── 12. C++ new 表达式与 heap_object ─────────────────────────

    def test_new_expression_heap_object(self):
        """C++ new expression should create a heap_object node."""
        src = """
struct Foo { int x; };
int m() {
    Foo* f = new Foo();
    return f->x;
}
"""
        data = run_worker(src, suffix=".cpp")
        # Should have a new instruction
        new_instrs = [n for n in data["nodes"]
                      if n.get("type") == "instruction" and n.get("kind") == "new"]
        self.assertGreaterEqual(len(new_instrs), 1)
        # Should have a heap_object node
        heap_nodes = find_nodes(data, node_type="heap_object")
        self.assertGreaterEqual(len(heap_nodes), 1)
        # Should have points_to edge
        points_to = find_edges(data, relation="points_to")
        self.assertGreaterEqual(len(points_to), 1)
        # Should have bridge edge
        bridge = find_edges(data, relation="bridge")
        self.assertGreaterEqual(len(bridge), 1)

    # ── 13. 方法整体范围 ─────────────────────────────────────────

    def test_function_end_line(self):
        """Function node should have end_line/end_column (whole range)."""
        src = """
int m(int x) {
    return x + 1;
}
"""
        data = run_worker(src)
        func_nodes = [n for n in data["nodes"]
                      if n.get("type") in ("function", "method")]
        self.assertGreaterEqual(len(func_nodes), 1)
        f = func_nodes[0]
        self.assertIn("end_line", f)
        self.assertIn("end_column", f)
        self.assertGreaterEqual(f["end_line"], f.get("start_line", 0))


if __name__ == "__main__":
    if not WORKER.exists():
        print(f"ERROR: clang worker not found at {WORKER}", file=sys.stderr)
        print("Please run: pixi run bash auni-clang/build.sh", file=sys.stderr)
        sys.exit(1)
    unittest.main(verbosity=2)
