package com.aunic.cfg;

import com.aunic.cfg.ir.Graph;
import com.aunic.cfg.ir.GraphNode;
import com.aunic.cfg.ir.GraphEdge;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.stream.Collectors;

import static org.junit.jupiter.api.Assertions.*;

class GraphBuilderTest {

    @Test
    void testSimpleVariableDeclaration() {
        String code = "public class Test {\n" +
                      "    public void test() {\n" +
                      "        int x = 10;\n" +
                      "    }\n" +
                      "}";
        
        Graph graph = new GraphBuilder().buildFromString(code, "Test.java");
        
        List<GraphNode> variableNodes = getNodesByType(graph, "variable");
        assertEquals(1, variableNodes.size(), "Should have 1 variable node");
        assertEquals("x", variableNodes.get(0).getName());
        
        List<GraphNode> identifierNodes = getNodesByType(graph, "identifier");
        assertEquals(1, identifierNodes.size(), "Should have 1 identifier node");
        assertEquals("x", identifierNodes.get(0).getName());
        
        List<GraphEdge> refEdges = getEdgesByRelation(graph, "ref");
        assertEquals(1, refEdges.size(), "Should have 1 ref edge");
        
        List<GraphEdge> assignEdges = getEdgesByRelation(graph, "assign_to");
        assertEquals(1, assignEdges.size(), "Should have 1 assign_to edge");
    }

    @Test
    void testFunctionCall() {
        String code = "public class Test {\n" +
                      "    public void test() {\n" +
                      "        int x = add(1, 2);\n" +
                      "    }\n" +
                      "    public int add(int a, int b) {\n" +
                      "        return a + b;\n" +
                      "    }\n" +
                      "}";
        
        Graph graph = new GraphBuilder().buildFromString(code, "Test.java");
        
        List<GraphNode> functionNodes = getNodesByType(graph, "function");
        assertTrue(functionNodes.size() >= 2, "Should have at least 2 function nodes");

        List<GraphNode> identifierNodes = getNodesByType(graph, "identifier").stream().filter(n -> "x".equals(n.getName())).collect(Collectors.toList());
        assertTrue(identifierNodes.size() == 1, "Should have 1 identifier node named x");
        
        List<GraphEdge> callEdges = getEdgesByRelation(graph, "calls");
        assertEquals(1, callEdges.size(), "Should have 1 calls edge");
        
        List<GraphEdge> argumentEdges = getEdgesByRelation(graph, "argument_to");
        assertEquals(2, argumentEdges.size(), "Should have 2 argument_to edges");
    }

        @Test
    void testCallInstruction() {
        String code = "public class Test {\n" +
                      "    public void test() {\n" +
                      "        int sum = 10;\n" +
                      "        System.out.println(sum);\n" +
                      "    }\n" +
                      "}";
        
        Graph graph = new GraphBuilder().buildFromString(code, "Test.java");
        
        List<GraphNode> instructionNodes = getNodesByType(graph, "identifier");
        assertTrue(instructionNodes.size() == 2, "Should have 2 identifier nodes");
    }

    @Test
    void testObjectCreation() {
        String code = "public class Test {\n" +
                      "    public void test() {\n" +
                      "        Object obj = new Object();\n" +
                      "    }\n" +
                      "}";
        
        Graph graph = new GraphBuilder().buildFromString(code, "Test.java");
        
        List<GraphNode> heapObjectNodes = getNodesByType(graph, "heap_object");
        assertEquals(1, heapObjectNodes.size(), "Should have 1 heap_object node");
        
        List<GraphEdge> pointsToEdges = getEdgesByRelation(graph, "points_to");
        assertEquals(1, pointsToEdges.size(), "Should have 1 points_to edge");
    }

    @Test
    void testIfStatement() {
        String code = "public class Test {\n" +
                      "    public void test(int x) {\n" +
                      "        if (x > 0) {\n" +
                      "            x = 1;\n" +
                      "        }\n" +
                      "    }\n" +
                      "}";
        
        Graph graph = new GraphBuilder().buildFromString(code, "Test.java");
        
        List<GraphNode> instructionNodes = getNodesByType(graph, "instruction");
        assertTrue(instructionNodes.size() >= 2, "Should have at least 2 instruction nodes");
        
        boolean hasCondition = instructionNodes.stream()
                .anyMatch(n -> "condition".equals(n.getName()));
        assertTrue(hasCondition, "Should have a condition instruction");
    }

    @Test
    void testForLoop() {
        String code = "public class Test {\n" +
                      "    public void test() {\n" +
                      "        for (int i = 0; i < 10; i++) {\n" +
                      "            System.out.println(i);\n" +
                      "        }\n" +
                      "    }\n" +
                      "}";
        
        Graph graph = new GraphBuilder().buildFromString(code, "Test.java");
        
        List<GraphNode> variableNodes = getNodesByType(graph, "variable");
        assertEquals(1, variableNodes.size(), "Should have 1 variable node");
        assertEquals("i", variableNodes.get(0).getName());
    }

    @Test
    void testReturnStatement() {
        String code = "public class Test {\n" +
                      "    public int test() {\n" +
                      "        return 42;\n" +
                      "    }\n" +
                      "}";
        
        Graph graph = new GraphBuilder().buildFromString(code, "Test.java");
        
        List<GraphNode> instructionNodes = getNodesByType(graph, "instruction");
        boolean hasReturn = instructionNodes.stream()
                .anyMatch(n -> "return".equals(n.getName()));
        assertTrue(hasReturn, "Should have a return instruction");
    }

    @Test
    void testMultipleVariables() {
        String code = "public class Test {\n" +
                      "    public void test() {\n" +
                      "        int a = 1;\n" +
                      "        int b = 2;\n" +
                      "        int c = a + b;\n" +
                      "    }\n" +
                      "}";
        
        Graph graph = new GraphBuilder().buildFromString(code, "Test.java");
        
        List<GraphNode> variableNodes = getNodesByType(graph, "variable");
        assertEquals(3, variableNodes.size(), "Should have 3 variable nodes");
        
        List<GraphNode> identifierNodes = getNodesByType(graph, "identifier");
        assertEquals(5, identifierNodes.size(), "Should have 5 identifier nodes (a, b, a, b, c)");
    }

    @Test
    void testParameterHandling() {
        String code = "public class Test {\n" +
                      "    public void test(int param1, String param2) {\n" +
                      "        int x = param1;\n" +
                      "    }\n" +
                      "}";
        
        Graph graph = new GraphBuilder().buildFromString(code, "Test.java");
        
        List<GraphNode> parameterNodes = getNodesByType(graph, "parameter");
        assertEquals(2, parameterNodes.size(), "Should have 2 parameter nodes");
        
        List<GraphEdge> paramToEdges = getEdgesByRelation(graph, "parameter_to");
        assertEquals(2, paramToEdges.size(), "Should have 2 parameter_to edges");
    }

    @Test
    void testPositionAccuracy() {
        String code = "public class Test {\n" +
                      "    public void test() {\n" +
                      "        int sum = 0;\n" +
                      "    }\n" +
                      "}";
        
        Graph graph = new GraphBuilder().buildFromString(code, "Test.java");
        
        List<GraphNode> identifierNodes = getNodesByType(graph, "identifier");
        GraphNode sumIdent = identifierNodes.stream()
                .filter(n -> "sum".equals(n.getName()))
                .findFirst()
                .orElse(null);
        
        assertNotNull(sumIdent, "Should find identifier 'sum'");
        assertEquals(2, sumIdent.getStartLine(), "Identifier 'sum' should start at line 3 (0-indexed)");
        
        int nameLength = "sum".length();
        assertEquals(sumIdent.getStartColumn() + nameLength, sumIdent.getEndColumn(), 
                "Identifier end column should be start + name length");
    }

    @Test
    void testDataflowEdges() {
        String code = "public class Test {\n" +
                      "    public void test() {\n" +
                      "        int x = 1;\n" +
                      "        int y = x;\n" +
                      "    }\n" +
                      "}";
        
        Graph graph = new GraphBuilder().buildFromString(code, "Test.java");
        List<GraphEdge> dataflowEdges = getEdgesByRelation(graph, "dataflow");
        assertTrue(dataflowEdges.size() >= 1, "Should have at least 1 dataflow edge");
    }

    private List<GraphNode> getNodesByType(Graph graph, String type) {
        return graph.getNodes().stream()
                .filter(n -> type.equals(n.getNodeType()))
                .collect(Collectors.toList());
    }

    private List<GraphEdge> getEdgesByRelation(Graph graph, String relation) {
        return graph.getEdges().stream()
                .filter(e -> relation.equals(e.getRelation()))
                .collect(Collectors.toList());
    }
}