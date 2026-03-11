# Aunic VSCode Extension

VSCode extension for Aunic LSP server. This extension is designed to demonstrate basic VSCode extension functionality and provide a debugging environment.

## Features

- Basic extension structure
- Test command to verify functionality
- Debugging support

## Prerequisites

- VSCode
- Node.js (managed by pixi)
- TypeScript

## Getting Started

### 1. Install Dependencies

```bash
# From the project root
pixi run npm install
```

### 2. Build the Extension

```bash
# From the vscode directory
pixi run npm run compile
```

### 3. Debug the Extension

1. Open the `vscode` directory in VSCode
2. Press `F5` or go to the Run and Debug view and select "Extension" configuration
3. Click the green play button to start debugging
4. A new VSCode window will open with the extension loaded

### 4. Test the Extension

1. In the debug window, open the Command Palette (`Ctrl+Shift+P`)
2. Type "Aunic: Test Command" and select it
3. You should see an information message and console output

## Debugging Steps

1. **Set Breakpoints**: Open `src/extension.ts` and set breakpoints by clicking on the left margin
2. **Start Debugging**: Press `F5` to start debugging
3. **Trigger Extension Code**: Run the "Aunic: Test Command" from the Command Palette
4. **Inspect Variables**: When the breakpoint is hit, inspect variables in the Debug view
5. **Step Through Code**: Use the debugging toolbar to step through code
6. **View Console Output**: Check the Debug Console for log messages

## Files

- `src/extension.ts`: Main extension code
- `package.json`: Extension configuration
- `tsconfig.json`: TypeScript configuration
- `.vscode/launch.json`: Debug configuration
- `.vscode/tasks.json`: Build tasks

## Output

When the extension is activated, you should see the following output in the Debug Console:

```
Aunic VSCode Extension activated!
Aunic VSCode Extension initialized and ready for debugging!
```

When you run the test command:

```
Aunic test command executed!
```

## License

ISC
