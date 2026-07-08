package com.aunic.cfg;

import com.github.javaparser.JavaParser;
import com.github.javaparser.ast.CompilationUnit;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

/**
 * Unit tests for {@link JavaCfgWorker}'s parsing logic.
 *
 * <p>These tests verify that each Java statement kind is parsed into the
 * expected {@link JavaCfgWorker.FunctionCfgInfo}/{@link JavaCfgWorker.InstructionInfo}
 * structure, matching the schema documented in <a href="../../../../SCHEMA.md">SCHEMA.md</a>.
 *
 * <p>They call {@link JavaCfgWorker#parseCompilationUnit} directly (package-private)
 * and inspect the returned in-memory structures, avoiding gRPC/JSON I/O.
 */
class JavaCfgWorkerTest {

    /** Helper: parse a Java source string and return the first function's CFG info. */
    private static CfgDataStructures.FunctionCfgInfo parseFirst(String source) {
        JavaParser parser = new JavaParser();
        CompilationUnit cu = parser.parse(source).getResult()
                .orElseThrow(() -> new RuntimeException("parse failed"));
        List<CfgDataStructures.FunctionCfgInfo> funcs =
                JavaCfgWorker.parseCompilationUnit(cu, "Test.java");
        assertEquals(1, funcs.size(), "expected exactly 1 method");
        return funcs.get(0);
    }

    // ── 1. 方法节点基本信息 ──────────────────────────────────────────

    @Test
    void testMethodSignatureAndNameSpan() {
        String src = "package com.example;\n" +
                     "class C {\n" +
                     "    int add(int a, int b) {\n" +
                     "        return a + b;\n" +
                     "    }\n" +
                     "}\n";
        var func = parseFirst(src);

        assertEquals("add", func.name);
        assertEquals("com.example.C.add(int,int):int", func.signature);
        assertEquals("int", func.returnType);
        assertEquals("C", func.className);
        assertFalse(func.isNative);

        // name span: "add" is on line 2 (0-indexed: package=0, class=1, method=2)
        // "    int add" → "add" starts at column 8 (0-indexed)
        // end_column is now exclusive (one past last char): "add" → 11
        assertEquals(2, func.nameStartLine);
        assertEquals(8, func.nameStartColumn);
        assertEquals(2, func.nameEndLine);
        assertEquals(11, func.nameEndColumn);
        // Whole-method span: covers "int add(int a, int b) { ... }"
        assertEquals(2, func.startLine);
        assertEquals(4, func.startColumn);  // "    int add..." → col 4
        assertEquals(4, func.endLine);      // closing "}" on line 5 (0-indexed 4)
    }

    @Test
    void testNativeMethod() {
        String src = "class C {\n" +
                     "    native int compute(int x);\n" +
                     "}\n";
        var func = parseFirst(src);
        assertTrue(func.isNative);
    }

    // ── 2. 参数节点 ────────────────────────────────────────────────

    @Test
    void testParameters() {
        String src = "class C {\n" +
                     "    int add(int a, int b) {\n" +
                     "        return a + b;\n" +
                     "    }\n" +
                     "}\n";
        var func = parseFirst(src);

        assertEquals(2, func.parameters.size());
        assertArrayEquals(new String[]{"a", "int"}, func.parameters.get(0));
        assertArrayEquals(new String[]{"b", "int"}, func.parameters.get(1));

        // parameter spans: first param "a" is on line 1 (0-indexed)
        assertEquals(1, func.parameterSpans.get(0)[0]);
        assertTrue(func.parameterSpans.get(0)[1] >= 0);
    }

    // ── 3. 变量声明 ────────────────────────────────────────────────

    @Test
    void testVariableDeclaration() {
        String src = "class C {\n" +
                     "    void m() {\n" +
                     "        int sum = 42;\n" +
                     "    }\n" +
                     "}\n";
        var func = parseFirst(src);

        // One variable declared: sum
        assertEquals(1, func.localVars.size());
        assertEquals("sum", func.localVars.get(0).name);
        assertEquals("int", func.localVars.get(0).type);

        // The assign instruction should have assignedVar = "sum"
        var instrs = func.blocks.get(0).instructions;
        assertEquals(1, instrs.size());
        assertEquals("assign", instrs.get(0).kind);
        assertEquals("sum", instrs.get(0).assignedVar);
    }

    @Test
    void testVariableDeclarationWithCallInitializer() {
        String src = "class C {\n" +
                     "    int add(int a, int b) { return a + b; }\n" +
                     "    void m() {\n" +
                     "        int sum = add(1, 2);\n" +
                     "    }\n" +
                     "}\n";
        var funcs = JavaCfgWorker.parseCompilationUnit(
                new JavaParser().parse(src).getResult().orElseThrow(),
                "Test.java");
        // find m()
        var m = funcs.stream().filter(f -> f.name.equals("m")).findFirst().orElseThrow();

        assertEquals(1, m.localVars.size());
        assertEquals("sum", m.localVars.get(0).name);
        assertEquals("int", m.localVars.get(0).type);

        // Expect: call instruction (for add(1,2)) then assign instruction
        var instrs = m.blocks.get(0).instructions;
        assertTrue(instrs.size() >= 2);
        assertEquals("call", instrs.get(0).kind);
        // No package → signature is "C.add(int,int):int"
        assertEquals("C.add(int,int):int", instrs.get(0).callTarget);
        assertEquals("assign", instrs.get(1).kind);
        assertEquals("sum", instrs.get(1).assignedVar);
    }

    // ── 4. 方法调用 ────────────────────────────────────────────────

    @Test
    void testCallInstructionWithLocalTarget() {
        String src = "class C {\n" +
                     "    int add(int a, int b) { return a + b; }\n" +
                     "    void m() {\n" +
                     "        add(1, 2);\n" +
                     "    }\n" +
                     "}\n";
        var funcs = JavaCfgWorker.parseCompilationUnit(
                new JavaParser().parse(src).getResult().orElseThrow(),
                "Test.java");
        var m = funcs.stream().filter(f -> f.name.equals("m")).findFirst().orElseThrow();

        var instrs = m.blocks.get(0).instructions;
        assertEquals(1, instrs.size());
        assertEquals("call", instrs.get(0).kind);
        // callTarget should be resolved to the local method signature
        assertTrue(instrs.get(0).callTarget.contains("add"));
        assertTrue(instrs.get(0).callTarget.contains("int,int"));
    }

    @Test
    void testCallInstructionWithUnknownTarget() {
        String src = "class C {\n" +
                     "    void m() {\n" +
                     "        System.out.println(\"hi\");\n" +
                     "    }\n" +
                     "}\n";
        var func = parseFirst(src);

        var instrs = func.blocks.get(0).instructions;
        assertEquals(1, instrs.size());
        assertEquals("call", instrs.get(0).kind);
        // println is not a local method → callTarget uses "println(?)" format
        // so all references to the same unknown callee merge into one node.
        assertEquals("println(?)", instrs.get(0).callTarget);
    }

    // ── 5. 赋值语句 ────────────────────────────────────────────────

    @Test
    void testSimpleAssignment() {
        String src = "class C {\n" +
                     "    void m() {\n" +
                     "        int x = 1;\n" +
                     "        x = 2;\n" +
                     "    }\n" +
                     "}\n";
        var func = parseFirst(src);

        var instrs = func.blocks.get(0).instructions;
        // First: "int x = 1" → assign with assignedVar "x"
        assertEquals("assign", instrs.get(0).kind);
        assertEquals("x", instrs.get(0).assignedVar);
        // Second: "x = 2" → assign with assignedVar "x"
        assertEquals("assign", instrs.get(1).kind);
        assertEquals("x", instrs.get(1).assignedVar);
    }

    // ── 6. if 语句 CFG ─────────────────────────────────────────────

    @Test
    void testIfStatementCfg() {
        String src = "class C {\n" +
                     "    void m(int x) {\n" +
                     "        if (x > 0) {\n" +
                     "            x = 1;\n" +
                     "        } else {\n" +
                     "            x = 2;\n" +
                     "        }\n" +
                     "    }\n" +
                     "}\n";
        var func = parseFirst(src);

        // Expect blocks: entry, if_then, if_else, if_merge (at least)
        assertTrue(func.blocks.size() >= 3, "expected at least 3 blocks for if/else");

        // Find the entry block with a branch terminator
        var entryBB = func.blocks.get(0);
        assertEquals("branch", entryBB.terminatorType);
        assertEquals("x > 0", entryBB.terminatorCondition);
        assertNotNull(entryBB.terminatorTrueBB);
        assertNotNull(entryBB.terminatorFalseBB);
    }

    @Test
    void testIfStatementWithoutElse() {
        String src = "class C {\n" +
                     "    void m(int x) {\n" +
                     "        if (x > 0) {\n" +
                     "            x = 1;\n" +
                     "        }\n" +
                     "    }\n" +
                     "}\n";
        var func = parseFirst(src);

        var entryBB = func.blocks.get(0);
        assertEquals("branch", entryBB.terminatorType);
        // Without else, false branch should point to merge block
        assertNotNull(entryBB.terminatorFalseBB);
    }

    // ── 7. for 语句 CFG ────────────────────────────────────────────

    @Test
    void testForStatementCfg() {
        String src = "class C {\n" +
                     "    void m(int n) {\n" +
                     "        int sum = 0;\n" +
                     "        for (int i = 0; i < n; i++) {\n" +
                     "            sum += i;\n" +
                     "        }\n" +
                     "    }\n" +
                     "}\n";
        var func = parseFirst(src);

        // Expect blocks including: entry, for_header, for_body, for_update, for_exit
        assertTrue(func.blocks.size() >= 4, "expected at least 4 blocks for for-loop");

        // The for_header block should have a branch terminator with condition "i < n"
        var headerBB = func.blocks.stream()
                .filter(b -> b.label.contains("for_header"))
                .findFirst()
                .orElseThrow(() -> new AssertionError("no for_header block"));
        assertEquals("branch", headerBB.terminatorType);
        assertEquals("i < n", headerBB.terminatorCondition);
    }

    @Test
    void testForLoopVariableDeclaration() {
        String src = "class C {\n" +
                     "    void m() {\n" +
                     "        for (int i = 0; i < 10; i++) {\n" +
                     "        }\n" +
                     "    }\n" +
                     "}\n";
        var func = parseFirst(src);

        // The for-loop init variable "i" should be in localVars
        assertTrue(func.localVars.stream().anyMatch(v -> v.name.equals("i")),
                   "expected 'i' in localVars, got: " + func.localVars);
    }

    // ── 8. return 语句 ─────────────────────────────────────────────

    @Test
    void testReturnStatement() {
        String src = "class C {\n" +
                     "    int m() {\n" +
                     "        return 42;\n" +
                     "    }\n" +
                     "}\n";
        var func = parseFirst(src);

        var instrs = func.blocks.get(0).instructions;
        assertEquals(1, instrs.size());
        assertEquals("return", instrs.get(0).kind);
        assertEquals("return", func.blocks.get(0).terminatorType);
    }

    @Test
    void testReturnWithCall() {
        String src = "class C {\n" +
                     "    int add(int a, int b) { return a + b; }\n" +
                     "    int m() {\n" +
                     "        return add(1, 2);\n" +
                     "    }\n" +
                     "}\n";
        var funcs = JavaCfgWorker.parseCompilationUnit(
                new JavaParser().parse(src).getResult().orElseThrow(),
                "Test.java");
        var m = funcs.stream().filter(f -> f.name.equals("m")).findFirst().orElseThrow();

        var instrs = m.blocks.get(0).instructions;
        // Expect: call instruction (for add(1,2)) then return instruction
        assertTrue(instrs.size() >= 2);
        assertEquals("call", instrs.get(0).kind);
        assertEquals("return", instrs.get(1).kind);
    }

    // ── 9. 指令位置信息 ────────────────────────────────────────────

    @Test
    void testInstructionLocation() {
        String src = "class C {\n" +
                     "    void m() {\n" +
                     "        int x = 1;\n" +
                     "    }\n" +
                     "}\n";
        var func = parseFirst(src);

        var instr = func.blocks.get(0).instructions.get(0);
        assertTrue(instr.hasLocation);
        // "int x = 1;" is on line 3 (1-indexed) → 2 (0-indexed)
        assertEquals(2, instr.start.line);
        assertTrue(instr.start.column >= 0);
        assertTrue(instr.end.line >= instr.start.line);
    }

    // ── 10. while 语句 CFG ─────────────────────────────────────────

    @Test
    void testWhileStatementCfg() {
        String src = "class C {\n" +
                     "    void m(int n) {\n" +
                     "        while (n > 0) {\n" +
                     "            n--;\n" +
                     "        }\n" +
                     "    }\n" +
                     "}\n";
        var func = parseFirst(src);

        var headerBB = func.blocks.stream()
                .filter(b -> b.label.contains("while_header"))
                .findFirst()
                .orElseThrow(() -> new AssertionError("no while_header block"));
        assertEquals("branch", headerBB.terminatorType);
        assertEquals("n > 0", headerBB.terminatorCondition);
    }

    // ── 11. 变量名 span ────────────────────────────────────────────

    @Test
    void testVariableNameSpan() {
        String src = "class C {\n" +
                     "    void m() {\n" +
                     "        int sum = 42;\n" +
                     "    }\n" +
                     "}\n";
        var func = parseFirst(src);

        assertEquals(1, func.localVars.size());
        var v = func.localVars.get(0);
        assertEquals("sum", v.name);
        // "        int sum" → "sum" starts at col 12 (0-indexed), ends at col 15 (exclusive)
        assertEquals(2, v.startLine);
        assertEquals(12, v.startColumn);
        assertEquals(2, v.endLine);
        assertEquals(15, v.endColumn);
        // definingInstrId should point to the assign instruction
        if (!func.blocks.get(0).instructions.isEmpty()) {
            long firstInstrId = func.blocks.get(0).instructions.get(0).id;
            assertEquals(firstInstrId, v.definingInstrId);
        }
    }

    // ── 12. new 表达式与 heap_object ───────────────────────────────

    @Test
    void testNewExpressionCreatesHeapObject() {
        String src = "class C {\n" +
                     "    void m() {\n" +
                     "        Foo f = new Foo();\n" +
                     "    }\n" +
                     "}\n" +
                     "class Foo {}\n";
        var func = parseFirst(src);

        // One heap object should be created with type "Foo"
        assertEquals(1, func.heapObjects.size());
        var heap = func.heapObjects.get(0);
        assertEquals("Foo", heap[1]);  // type
        // line should be 2 (0-indexed)
        assertEquals("2", heap[2]);

        // The instruction list should contain a `new` instruction
        var newInstrs = func.blocks.get(0).instructions.stream()
                .filter(i -> "new".equals(i.kind))
                .toList();
        assertEquals(1, newInstrs.size());
        assertEquals("Foo", newInstrs.get(0).newType);
    }

    @Test
    void testNewExpressionArgumentExtraction() {
        // `new Foo(bar())` should still extract the nested call to bar().
        String src = "class C {\n" +
                     "    void bar() {}\n" +
                     "    void m() {\n" +
                     "        Foo f = new Foo(bar());\n" +
                     "    }\n" +
                     "}\n" +
                     "class Foo {}\n";
        var funcs = JavaCfgWorker.parseCompilationUnit(
                new JavaParser().parse(src).getResult().orElseThrow(),
                "Test.java");
        var m = funcs.stream().filter(f -> f.name.equals("m")).findFirst().orElseThrow();

        // Should have: call (bar), new (Foo), assign (f = ...)
        var callInstrs = m.blocks.get(0).instructions.stream()
                .filter(i -> "call".equals(i.kind))
                .toList();
        var newInstrs = m.blocks.get(0).instructions.stream()
                .filter(i -> "new".equals(i.kind))
                .toList();
        assertEquals(1, callInstrs.size());
        assertEquals(1, newInstrs.size());
    }

    // ── 13. 参数名 span 精度 ───────────────────────────────────────

    @Test
    void testParameterNameSpanPrecision() {
        String src = "class C {\n" +
                     "    int add(int a, int b) {\n" +
                     "        return a + b;\n" +
                     "    }\n" +
                     "}\n";
        var func = parseFirst(src);

        // "    int add(int a, int b)"
        //  0    4   8  11  16  20 23
        // "a" is at col 16, end exclusive → 17
        // "b" is at col 23, end exclusive → 24
        assertEquals(2, func.parameterSpans.size());
        var spanA = func.parameterSpans.get(0);
        var spanB = func.parameterSpans.get(1);
        assertEquals(1, spanA[0]);  // line
        assertEquals(16, spanA[1]); // start column
        assertEquals(1, spanA[2]);  // end line
        assertEquals(17, spanA[3]); // end column (exclusive)
        assertEquals(1, spanB[0]);
        assertEquals(23, spanB[1]);
        assertEquals(1, spanB[2]);
        assertEquals(24, spanB[3]);
    }
}
