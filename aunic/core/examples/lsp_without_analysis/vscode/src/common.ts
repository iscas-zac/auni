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
