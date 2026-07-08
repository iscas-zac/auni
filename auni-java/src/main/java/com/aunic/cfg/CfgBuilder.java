package com.aunic.cfg;

import com.github.javaparser.ast.Node;
import com.github.javaparser.ast.expr.NameExpr;
import java.util.ArrayList;
import java.util.List;

public class CfgBuilder {
    private final String funcSig;
    private int bbCounter = 0;
    private int instrCounter = 0;
    private CfgDataStructures.BasicBlockInfo currentBB = null;
    private boolean hasCurrentBB = false;
    private final List<CfgDataStructures.BasicBlockInfo> finishedBlocks = new ArrayList<>();

    public CfgBuilder(String funcSig) {
        this.funcSig = funcSig;
    }

    public long nextBBId(String hint) {
        return bbCounter++;
    }

    public long nextInstrId(String kind) {
        return instrCounter++;
    }

    public CfgDataStructures.BasicBlockInfo currentBB() {
        return currentBB;
    }

    public void startBB(String hint) {
        if (hasCurrentBB && !currentBB.instructions.isEmpty()) {
            if (currentBB.terminatorType.isEmpty()) {
                currentBB.terminatorType = "jump";
                currentBB.terminatorJumpTarget = 0;
            }
            finishedBlocks.add(currentBB);
        }
        currentBB = new CfgDataStructures.BasicBlockInfo();
        currentBB.id = nextBBId(hint);
        currentBB.label = hint;
        currentBB.attributes.put("function", funcSig);
        currentBB.attributes.put("label", hint);
        hasCurrentBB = true;
    }

    public void setTerminatorJump(long target) {
        currentBB.terminatorType = "jump";
        currentBB.terminatorJumpTarget = target;
    }

    public void setTerminatorBranch(String condition, long trueBB, long falseBB) {
        currentBB.terminatorType = "branch";
        currentBB.terminatorCondition = condition;
        currentBB.terminatorTrueBB = trueBB;
        currentBB.terminatorFalseBB = falseBB;
    }

    public void setTerminatorReturn() {
        currentBB.terminatorType = "return";
    }

    public void setTerminatorUnreachable() {
        currentBB.terminatorType = "unreachable";
    }

    private void fillLocation(CfgDataStructures.InstructionInfo instr, Node node) {
        if (node.getRange().isPresent()) {
            var range = node.getRange().get();
            instr.start = new CfgDataStructures.Location(range.begin.line - 1, range.begin.column - 1, -1);
            instr.end = new CfgDataStructures.Location(range.end.line - 1, range.end.column, -1);
            instr.hasLocation = true;
        } else {
            instr.hasLocation = false;
        }
    }

    public long addInstruction(String kind, String text, Node node) {
        CfgDataStructures.InstructionInfo instr = new CfgDataStructures.InstructionInfo();
        instr.id = nextInstrId(kind);
        instr.kind = kind;
        instr.text = text;
        fillLocation(instr, node);
        instr.attributes.put("function", funcSig);
        instr.attributes.put("kind", kind);
        instr.attributes.put("text", text);
        node.findAll(NameExpr.class).forEach(n ->
                instr.usedVars.add(n.getNameAsString()));
        currentBB.instructions.add(instr);
        return instr.id;
    }

    public long addInstruction(String kind, String text, Node node,
                                String assignedVar, String callTarget, List<String> callArgs) {
        CfgDataStructures.InstructionInfo instr = new CfgDataStructures.InstructionInfo();
        instr.id = nextInstrId(kind);
        instr.kind = kind;
        instr.text = text;
        instr.assignedVar = assignedVar != null ? assignedVar : "";
        instr.callTarget = callTarget != null ? callTarget : "";
        if (callArgs != null) instr.callArgs.addAll(callArgs);
        fillLocation(instr, node);
        instr.attributes.put("function", funcSig);
        instr.attributes.put("kind", kind);
        instr.attributes.put("text", text);
        if (assignedVar != null && !assignedVar.isEmpty()) {
            instr.attributes.put("assigned_var", assignedVar);
        }
        if (callTarget != null && !callTarget.isEmpty()) {
            instr.attributes.put("call_target", callTarget);
        }
        node.findAll(NameExpr.class).forEach(n ->
                instr.usedVars.add(n.getNameAsString()));
        currentBB.instructions.add(instr);
        return instr.id;
    }

    public long addNewInstruction(String text, Node node, String newType) {
        CfgDataStructures.InstructionInfo instr = new CfgDataStructures.InstructionInfo();
        instr.id = nextInstrId("new");
        instr.kind = "new";
        instr.text = text;
        instr.newType = newType != null ? newType : "";
        fillLocation(instr, node);
        instr.attributes.put("function", funcSig);
        instr.attributes.put("kind", "new");
        instr.attributes.put("text", text);
        if (newType != null && !newType.isEmpty()) {
            instr.attributes.put("new_type", newType);
        }
        node.findAll(NameExpr.class).forEach(n ->
                instr.usedVars.add(n.getNameAsString()));
        currentBB.instructions.add(instr);
        return instr.id;
    }

    public List<CfgDataStructures.BasicBlockInfo> finish() {
        if (hasCurrentBB) {
            if (currentBB.terminatorType.isEmpty()) {
                currentBB.terminatorType = "return";
            }
            finishedBlocks.add(currentBB);
            currentBB = null;
            hasCurrentBB = false;
        }
        return finishedBlocks;
    }
}
