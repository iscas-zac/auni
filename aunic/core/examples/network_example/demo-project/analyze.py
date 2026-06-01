import sys
import json

CONNECT_PORT = 8080


def analyze_data(input_file: str) -> dict:
    with open(input_file, "r") as f:
        lines = f.readlines()

    result = {
        "line_count": len(lines),
        "input_file": input_file,
    }
    return result


def format_output(data: dict) -> str:
    return json.dumps(data, indent=2)


if __name__ == "__main__":
    if len(sys.argv) > 1:
        result = analyze_data(sys.argv[1])
        print(format_output(result))
    else:
        print("Usage: python analyze.py <input_file>")
