#!/usr/bin/env python3
"""Display cached graph data from auni's SQLite cache database.

Usage:
    python scripts/cache_view.py [path/to/cache.db] [command] [filter]

Commands:
    (default)     Show overview + task results
    tasks         Show task-level cache results
    nodes [type]  Show nodes, optionally filtered by type
    edges [rel]   Show edges, optionally filtered by relation
    neighbors [name]  Show neighbors of a node

If no path is given, defaults to .auni/cache.db
"""

import sqlite3
import sys
import os
import json
from pathlib import Path


def print_section(title):
    print(f"\n{'='*60}")
    print(f"  {title}")
    print(f"{'='*60}")


def show_overview(conn):
    """Show overall cache statistics."""
    print_section("Cache Overview")

    tables = {row[0] for row in conn.execute("SELECT name FROM sqlite_master WHERE type='table'").fetchall()}

    task_count = conn.execute("SELECT COUNT(*) FROM task_results").fetchone()[0] if 'task_results' in tables else 0
    node_count = conn.execute("SELECT COUNT(*) FROM nodes").fetchone()[0]
    edge_count = conn.execute("SELECT COUNT(*) FROM edges").fetchone()[0]

    print(f"  Tasks cached:   {task_count}")
    print(f"  Nodes stored:   {node_count}")
    print(f"  Edges stored:   {edge_count}")

    # Node type distribution
    print("\n  Node types:")
    for row in conn.execute("SELECT node_type, COUNT(*) as cnt FROM nodes GROUP BY node_type ORDER BY cnt DESC"):
        print(f"    {row[0]:30s} {row[1]:>6d}")

    # Edge relation distribution
    print("\n  Edge relations:")
    for row in conn.execute("SELECT relation, COUNT(*) as cnt FROM edges GROUP BY relation ORDER BY cnt DESC"):
        print(f"    {row[0]:30s} {row[1]:>6d}")


def show_tasks(conn):
    """Show task-level cache results."""
    print_section("Task Results")

    rows = conn.execute(
        "SELECT task_key, executor_name, task_name, input_description, tool_type, "
        "config_hash, input_hash, node_names, edge_descriptors, output_hash, timestamp "
        "FROM task_results ORDER BY timestamp"
    ).fetchall()

    if not rows:
        print("  (no tasks cached)")
        return

    for task_key, executor, task_name, input_desc, tool_type, config_hash, input_hash, node_names_json, edge_desc_json, output_hash, ts in rows:
        node_names = json.loads(node_names_json) if node_names_json else []
        edge_descs = json.loads(edge_desc_json) if edge_desc_json else []
        print(f"  [{executor}] {task_name}")
        print(f"    key:     {task_key}")
        if input_desc:
            print(f"    input:   {input_desc}")
        print(f"    tool:    {tool_type}")
        print(f"    config:  {config_hash}")
        print(f"    input_hash: {input_hash}")
        if output_hash:
            print(f"    output_hash: {output_hash}")
        print(f"    output:  {len(node_names)} nodes, {len(edge_descs)} edges")
        print(f"    time:    {ts}")
        print()


def show_nodes(conn, node_type=None, limit=50):
    """Show nodes, optionally filtered by type."""
    if node_type:
        print_section(f"Nodes (type={node_type})")
        rows = conn.execute(
            "SELECT id, node_type, name, attributes FROM nodes WHERE node_type = ? ORDER BY name LIMIT ?",
            (node_type, limit)
        ).fetchall()
    else:
        print_section(f"Nodes (top {limit})")
        rows = conn.execute(
            "SELECT id, node_type, name, attributes FROM nodes ORDER BY name LIMIT ?",
            (limit,)
        ).fetchall()

    if not rows:
        print("  (no nodes)")
        return

    for nid, ntype, name, attrs in rows:
        print(f"  [{nid:>4d}] {ntype:<20s} {name}")
        if attrs and attrs != '{}':
            print(f"         attrs: {attrs}")


def show_edges(conn, relation=None, limit=50):
    """Show edges, optionally filtered by relation."""
    if relation:
        print_section(f"Edges (relation={relation})")
        rows = conn.execute(
            "SELECT from_name, to_name, relation, confidence, provenance_json, attributes "
            "FROM edges WHERE relation = ? ORDER BY from_name LIMIT ?",
            (relation, limit)
        ).fetchall()
    else:
        print_section(f"Edges (top {limit})")
        rows = conn.execute(
            "SELECT from_name, to_name, relation, confidence, provenance_json, attributes "
            "FROM edges ORDER BY relation, from_name LIMIT ?",
            (limit,)
        ).fetchall()

    if not rows:
        print("  (no edges)")
        return

    for from_name, to_name, rel, conf, prov_json, attrs in rows:
        prov = json.loads(prov_json) if prov_json and prov_json != '{}' else {}
        tool_name = prov.get('tool_name', '')
        phase = prov.get('compilation_phase', '')
        prov_str = f" ({tool_name}/{phase})" if tool_name else ""
        print(f"  {from_name}")
        print(f"    --{rel}[{conf}]{prov_str}--> {to_name}")


def show_neighbors(conn, node_name, depth=1):
    """Show neighbors of a node."""
    print_section(f"Neighbors of '{node_name}' (depth={depth})")

    # Find the node
    row = conn.execute(
        "SELECT id, node_type, name, attributes FROM nodes WHERE name = ? OR name LIKE ?",
        (node_name, f"{node_name}%")
    ).fetchone()

    if not row:
        print(f"  Node '{node_name}' not found")
        return

    nid, ntype, name, attrs = row
    print(f"  Node: [{nid}] {ntype} {name}")

    # Outgoing edges (name-based)
    print("\n  Outgoing:")
    for row in conn.execute(
        "SELECT to_name, relation, confidence, provenance_json FROM edges WHERE from_name = ? OR from_name LIKE ?",
        (name, f"{name}%")
    ):
        prov = json.loads(row[3]) if row[3] and row[3] != '{}' else {}
        tool_name = prov.get('tool_name', '')
        prov_str = f" ({tool_name})" if tool_name else ""
        print(f"    --{row[1]}[{row[2]}]{prov_str}--> {row[0]}")

    # Incoming edges (name-based)
    print("\n  Incoming:")
    for row in conn.execute(
        "SELECT from_name, relation, confidence, provenance_json FROM edges WHERE to_name = ? OR to_name LIKE ?",
        (name, f"{name}%")
    ):
        prov = json.loads(row[3]) if row[3] and row[3] != '{}' else {}
        tool_name = prov.get('tool_name', '')
        prov_str = f" ({tool_name})" if tool_name else ""
        print(f"    <--{row[1]}[{row[2]}]{prov_str}-- {row[0]}")


def main():
    db_path = sys.argv[1] if len(sys.argv) > 1 else ".auni/cache.db"

    # Check if first arg is a command (not a file path)
    commands = {"tasks", "nodes", "edges", "neighbors"}
    if len(sys.argv) > 1 and sys.argv[1] in commands:
        cmd = sys.argv[1]
        db_path = ".auni/cache.db"
        cmd_args = sys.argv[2:]
    elif len(sys.argv) > 2 and sys.argv[2] in commands:
        cmd = sys.argv[2]
        cmd_args = sys.argv[3:]
    else:
        cmd = None
        cmd_args = []

    if not os.path.exists(db_path):
        print(f"Cache database not found: {db_path}")
        sys.exit(1)

    conn = sqlite3.connect(db_path)

    # Check tables exist
    tables = {row[0] for row in conn.execute("SELECT name FROM sqlite_master WHERE type='table'").fetchall()}
    if not {'nodes', 'edges'}.issubset(tables):
        print(f"Database does not appear to be an auni cache: {db_path}")
        sys.exit(1)

    if cmd == "tasks":
        show_tasks(conn)
    elif cmd == "nodes":
        node_type = cmd_args[0] if cmd_args else None
        show_nodes(conn, node_type)
    elif cmd == "edges":
        relation = cmd_args[0] if cmd_args else None
        show_edges(conn, relation)
    elif cmd == "neighbors":
        node_name = cmd_args[0] if cmd_args else ""
        show_neighbors(conn, node_name)
    else:
        # Default: show overview + tasks
        show_overview(conn)
        if 'task_results' in tables:
            show_tasks(conn)

    conn.close()


if __name__ == "__main__":
    main()
