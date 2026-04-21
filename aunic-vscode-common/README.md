# aunic-vscode-common

Aunic VSCode 扩展共享组件库，提供 Workers 和 Active Tasks 侧栏的通用实现。

## 安装

在 VSCode 扩展的 `package.json` 中添加依赖：

```json
{
  "dependencies": {
    "aunic-vscode-common": "file:../aunic-vscode-common"
  }
}
```

根据扩展所在目录调整相对路径。例如 `aunic/examples/taie/vscode/` 下的扩展使用：

```json
{
  "dependencies": {
    "aunic-vscode-common": "file:../../../../aunic-vscode-common"
  }
}
```

然后执行 `npm install`。

## 导出接口

### 类型

- **`ToolDescriptor`** — 工具描述信息
  - `name: string` — 工具名称
  - `version: string` — 版本号
  - `status: string` — 状态（如 `"Online"`）
  - `tool_type: string` — 工具类型（如 `"Inline"`, `"Builtin"`, `"External"`）
  - `interactions: InteractionDescriptor[]` — 提供的交互列表

- **`InteractionDescriptor`** — 交互描述
  - `name: string` — 交互名称
  - `description: string` — 交互描述

- **`TaskInfo`** — 任务信息
  - `trace_id: string`
  - `worker_id: string`
  - `interaction: string`
  - `start_time: number`

- **`AunicClient`** — LSP 客户端抽象接口
  - `sendRequest<R>(method: string, params: any): Promise<R>`
  - `onNotification(method: string, handler: (params: any) => void): vscode.Disposable`

### 组件

- **`WorkersTreeDataProvider`** — Workers 树视图数据提供者
- **`WorkerItem`** — Workers 树视图项
- **`TasksTreeDataProvider`** — Active Tasks 树视图数据提供者
- **`TaskItem`** — Active Tasks 树视图项

### 工具函数

- **`fetchWorkers(client: AunicClient | null): Promise<ToolDescriptor[]>`** — 从 LSP 服务器获取已注册的 Workers 列表
- **`fetchTasks(client: AunicClient | null): Promise<TaskInfo[]>`** — 从 LSP 服务器获取当前活跃任务列表
- **`registerTaskNotifications(client: AunicClient, tasksProvider: TasksTreeDataProvider): vscode.Disposable[]`** — 注册任务开始/完成通知监听

## 使用方法

### 1. 导入

```typescript
import {
    WorkersTreeDataProvider,
    TasksTreeDataProvider,
    fetchWorkers,
    registerTaskNotifications,
    AunicClient,
} from 'aunic-vscode-common';
```

### 2. 创建 Providers

```typescript
let workersProvider: WorkersTreeDataProvider;
let tasksProvider: TasksTreeDataProvider;

workersProvider = new WorkersTreeDataProvider();
tasksProvider = new TasksTreeDataProvider();

const workersTreeView = vscode.window.createTreeView('aunicWorkers', {
    treeDataProvider: workersProvider,
    showCollapseAll: true
});

const tasksTreeView = vscode.window.createTreeView('aunicTasks', {
    treeDataProvider: tasksProvider,
    showCollapseAll: false
});
```

TreeView ID 需要在 `package.json` 的 `contributes.views` 中声明。

### 3. 获取 Workers

```typescript
const workers = await fetchWorkers(client as AunicClient | null);
workersProvider.refresh(workers);
```

`fetchWorkers` 内部会调用 `aunic/listWorkers` 命令，并自动处理 `interactions` 为 `string[]` 或 `InteractionDescriptor[]` 两种格式。

### 4. 监听任务通知

```typescript
const taskDisposables = registerTaskNotifications(client as AunicClient, tasksProvider);
context.subscriptions.push(...taskDisposables);
```

这会注册 `aunic/taskStarted` 和 `aunic/taskCompleted` 两个通知，自动更新 TasksTreeDataProvider。

### 5. 监听 WorkerStatusChanged 通知（可选）

如果需要同时监听 `aunic/workerStatusChanged` 通知来处理任务状态和刷新 Workers：

```typescript
import { NotificationType } from 'vscode-languageclient/node';

const WorkerStatusChangedNotification = new NotificationType<any>('aunic/workerStatusChanged');

client.onNotification(WorkerStatusChangedNotification, (params) => {
    if (params.TaskStarted) {
        const { trace_id, worker_id, interaction } = params.TaskStarted;
        tasksProvider.addTask(trace_id, worker_id, interaction);
    } else if (params.TaskCompleted || params.TaskFailed) {
        const { trace_id } = params.TaskCompleted || params.TaskFailed;
        tasksProvider.removeTask(trace_id);
    } else {
        fetchWorkers(client as AunicClient | null).then(workers => {
            workersProvider.refresh(workers);
        });
    }
});
```

### 6. 客户端连接后刷新

```typescript
client.onDidChangeState((event) => {
    if (event.newState === 2) { // Running
        setTimeout(async () => {
            const workers = await fetchWorkers(client as AunicClient | null);
            workersProvider.refresh(workers);
        }, 1000);
    }
});
```

## Rust 端配合

VSCode 侧显示 Workers 需要 Rust 端注册工具。在 `LspServer::new()` 后调用 `register_tool`：

```rust
use aunic::{LspServer, ToolDescriptor, ToolType};

LspServer::new()
    .register_tool(ToolDescriptor::new("my_tool", env!("CARGO_PKG_VERSION"), ToolType::Inline))
    .on_hover(|uri, position, docs| { ... })
    .run();
```

对于 treesitter 内置工具，使用 `register_builtin_treesitter`：

```rust
LspServer::new()
    .register_tool(ToolDescriptor::new("my_tool", env!("CARGO_PKG_VERSION"), ToolType::Inline))
    .register_builtin_treesitter()
    .run();
```

## package.json 配置

扩展的 `package.json` 需要声明 TreeView：

```json
{
  "contributes": {
    "viewsContainers": {
      "activitybar": [
        {
          "id": "aunic-explorer",
          "title": "Aunic",
          "icon": "resources/server.svg"
        }
      ]
    },
    "views": {
      "aunic-explorer": [
        { "id": "aunicWorkers", "name": "Workers" },
        { "id": "aunicTasks", "name": "Active Tasks" }
      ]
    }
  }
}
```

## 完整示例

参见以下扩展的实现：

- `vscode/src/extension.ts` — 主扩展
- `aunic/examples/taie/vscode/src/extension.ts` — TAIE 扩展（含自定义 Methods 视图）
- `aunic/examples/lsptool/vscode/src/extension.ts` — LSP Tool 扩展
- `aunic/examples/location/vscode/src/extension.ts` — Location 扩展
- `aunic/examples/lsp_without_analysis/vscode/src/extension.ts` — 简单 LSP 扩展
