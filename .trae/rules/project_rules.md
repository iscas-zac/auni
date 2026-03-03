本项目用 pixi 管理系统包，不要直接用系统自带的 cargo java python 命令，而是使用 pixi run cargo 和 pixi run java 和 pixi run {name}.py 来分别运行各语言的构建过程，必要时也可以从 pixi 源添加其他工具。

不要锁版本，尽量让软件选择最新版本。

需要在 ./aunic 目录用 rust 实现核心逻辑。对于其他语言，也可以在根目录下新建对应的绑定。