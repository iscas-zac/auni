import * as vscode from 'vscode';

export interface InteractionDescriptor {
    name: string;
    description: string;
}

export interface ToolDescriptor {
    name: string;
    version: string;
    status: string;
    tool_type: string;
    interactions: InteractionDescriptor[];
}

export interface TaskInfo {
    trace_id: string;
    worker_id: string;
    interaction: string;
    start_time: number;
}

export interface AunicClient {
    sendRequest<R>(method: string, params: any): Promise<R>;
    onNotification(method: string, handler: (params: any) => void): vscode.Disposable;
}

export class WorkersTreeDataProvider implements vscode.TreeDataProvider<WorkerItem> {
    private _onDidChangeTreeData = new vscode.EventEmitter<WorkerItem | undefined | null | void>();
    readonly onDidChangeTreeData = this._onDidChangeTreeData.event;

    private workers: ToolDescriptor[] = [];

    refresh(workers: ToolDescriptor[]): void {
        this.workers = workers;
        this._onDidChangeTreeData.fire();
    }

    getTreeItem(element: WorkerItem): vscode.TreeItem {
        return element;
    }

    getChildren(element?: WorkerItem): vscode.ProviderResult<WorkerItem[]> {
        if (!element) {
            if (this.workers.length === 0) {
                return [new WorkerItem('(No workers available)', vscode.TreeItemCollapsibleState.None, 'empty')];
            }
            return this.workers.map(w => new WorkerItem(
                w.name,
                vscode.TreeItemCollapsibleState.Collapsed,
                'worker',
                w.status,
                w
            ));
        }

        if (element.contextValue === 'worker' && element.workerInfo) {
            const info = element.workerInfo;
            const items: WorkerItem[] = [
                new WorkerItem(`Version: ${info.version}`, vscode.TreeItemCollapsibleState.None, 'detail'),
                new WorkerItem(`Status: ${info.status}`, vscode.TreeItemCollapsibleState.None, 'detail', info.status),
                new WorkerItem(`Type: ${info.tool_type}`, vscode.TreeItemCollapsibleState.None, 'detail'),
            ];

            if (info.interactions.length > 0) {
                items.push(new WorkerItem(`Interactions:`, vscode.TreeItemCollapsibleState.Collapsed, 'interactions', undefined, info));
            } else {
                items.push(new WorkerItem(`Interactions: (none)`, vscode.TreeItemCollapsibleState.None, 'detail'));
            }

            return items;
        }

        if (element.contextValue === 'interactions' && element.workerInfo) {
            return element.workerInfo.interactions.map(
                i => new WorkerItem(`${i.name} - ${i.description}`, vscode.TreeItemCollapsibleState.None, 'interaction')
            );
        }

        return [];
    }
}

export class WorkerItem extends vscode.TreeItem {
    constructor(
        public readonly label: string,
        public readonly collapsibleState: vscode.TreeItemCollapsibleState,
        public readonly contextValue: string,
        public readonly status?: string,
        public readonly workerInfo?: ToolDescriptor
    ) {
        super(label, collapsibleState);

        if (contextValue === 'empty') {
            this.iconPath = new vscode.ThemeIcon('info');
        } else if (contextValue === 'worker') {
            if (status === 'Online') {
                this.iconPath = new vscode.ThemeIcon('check', new vscode.ThemeColor('charts.green'));
            } else {
                this.iconPath = new vscode.ThemeIcon('circle-slash', new vscode.ThemeColor('charts.red'));
            }
            this.description = status;
        } else if (contextValue === 'detail') {
            this.iconPath = new vscode.ThemeIcon('symbol-text');
        } else if (contextValue === 'interactions') {
            this.iconPath = new vscode.ThemeIcon('list-unordered');
        } else if (contextValue === 'interaction') {
            this.iconPath = new vscode.ThemeIcon('debug-step-into');
        }
    }
}

export class TasksTreeDataProvider implements vscode.TreeDataProvider<TaskItem> {
    private _onDidChangeTreeData = new vscode.EventEmitter<TaskItem | undefined | null | void>();
    readonly onDidChangeTreeData = this._onDidChangeTreeData.event;

    private tasks: Map<string, { workerId: string; interaction: string; startTime: Date }> = new Map();

    addTask(traceId: string, workerId: string, interaction: string): void {
        this.tasks.set(traceId, { workerId, interaction, startTime: new Date() });
        this._onDidChangeTreeData.fire();
    }

    removeTask(traceId: string): void {
        this.tasks.delete(traceId);
        this._onDidChangeTreeData.fire();
    }

    getTreeItem(element: TaskItem): vscode.TreeItem {
        return element;
    }

    getChildren(element?: TaskItem): vscode.ProviderResult<TaskItem[]> {
        if (element) {
            return [];
        }

        if (this.tasks.size === 0) {
            return [new TaskItem('(No active tasks)', vscode.TreeItemCollapsibleState.None, true)];
        }

        return Array.from(this.tasks.entries()).map(([traceId, task]) =>
            new TaskItem(
                `${task.interaction} (${task.workerId})`,
                vscode.TreeItemCollapsibleState.None,
                false,
                traceId
            )
        );
    }
}

export class TaskItem extends vscode.TreeItem {
    constructor(
        public readonly label: string,
        public readonly collapsibleState: vscode.TreeItemCollapsibleState,
        public readonly isEmpty: boolean = false,
        public readonly traceId?: string
    ) {
        super(label, collapsibleState);

        if (isEmpty) {
            this.contextValue = 'empty';
            this.iconPath = new vscode.ThemeIcon('info');
        } else {
            this.contextValue = 'task';
            this.iconPath = new vscode.ThemeIcon('sync~spin');
            this.tooltip = `Trace ID: ${traceId}`;
        }
    }
}

export async function fetchWorkers(client: AunicClient | null): Promise<ToolDescriptor[]> {
    if (!client) {
        return [];
    }

    try {
        const result = await client.sendRequest<any>('workspace/executeCommand', {
            command: 'aunic/listWorkers'
        });

        if (result && result.workers && Array.isArray(result.workers)) {
            return result.workers.map((w: any) => normalizeToolDescriptor(w));
        }
        return [];
    } catch {
        return [];
    }
}

export async function fetchTasks(client: AunicClient | null): Promise<TaskInfo[]> {
    if (!client) {
        return [];
    }

    try {
        const result = await client.sendRequest<any>('workspace/executeCommand', {
            command: 'aunic/listTasks'
        });

        if (result && result.tasks && Array.isArray(result.tasks)) {
            return result.tasks;
        }
        return [];
    } catch {
        return [];
    }
}

function normalizeToolDescriptor(w: any): ToolDescriptor {
    if (w.interactions && w.interactions.length > 0 && typeof w.interactions[0] === 'string') {
        return {
            name: w.name,
            version: w.version || '',
            status: w.status || 'Online',
            tool_type: w.tool_type || 'External',
            interactions: (w.interactions as string[]).map(i => ({ name: i, description: '' })),
        };
    }
    return {
        name: w.name,
        version: w.version || '',
        status: w.status || 'Online',
        tool_type: w.tool_type || 'External',
        interactions: w.interactions || [],
    };
}

export function registerTaskNotifications(
    client: AunicClient,
    tasksProvider: TasksTreeDataProvider
): vscode.Disposable[] {
    const startedDisposable = client.onNotification('aunic/taskStarted', (params: any) => {
        tasksProvider.addTask(params.trace_id, params.worker_id, params.interaction);
    });

    const completedDisposable = client.onNotification('aunic/taskCompleted', (params: any) => {
        tasksProvider.removeTask(params.trace_id);
    });

    return [startedDisposable, completedDisposable];
}
