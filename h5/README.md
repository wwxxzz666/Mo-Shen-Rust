# 墨神 Mo-Shen-Rust H5 Web 工作台

本目录为 `Mo-Shen-Rust` 的 Web 工作台前端静态资源，在构建 `storyagents` 二进制时通过 `rust-embed` 自动内嵌（已配置排除 `README.md`）。

## 文件组成

- `index.html`：首页、三工坊入口、三栏工作台、移动端章节抽屉、检查器与历史弹窗结构
- `styles.css`：东方诗意主题样式、三栏布局与 `<= 900px` 响应式章节抽屉样式
- `sse.js`：SSE 事件流解析辅助模块
- `studio_state.js`：试写有效性、进度快照、选区编辑、大纲草稿、锁章、Diff 与版本状态模块
- `app.js`：工作台交互逻辑、任务轮询/SSE、API 请求与错误处理

## 本地运行与开发

### 1. 使用内嵌 H5 启动（默认）

```bash
cargo run --release -- serve --host 127.0.0.1 --port 8000 --mode standard
# 或直接运行编译产物：
./target/release/storyagents serve --host 127.0.0.1 --port 8000 --mode standard
```

打开浏览器访问：

```text
http://127.0.0.1:8000/h5/
```

### 2. 开发模式热加载本地 `h5/`

修改前端文件时若希望免编译即时生效，可通过 `--h5-dir h5` 指定磁盘目录覆盖内嵌资源：

```bash
cargo run -- serve --host 127.0.0.1 --port 8000 --h5-dir h5
```

## 工作台核心能力（v1.0.0）

- **三工坊流程**：支持 `quick`（灵感工坊）/ `standard`（故事工坊）/ `deep`（长篇工坊）、200 字风格试写确认、试写风格继承与每章目标长度控制（300–5000）
- **三栏工作台与移动端抽屉**：左侧章节目录（锁章标识与上一版指示）、中间正文阅读/选区局部编辑、右侧按需展开的检查器（`大纲` / `重写与对比` / `版本记录`）；`<= 900px` 窄屏自动切换为章节抽屉
- **确认前可编辑大纲**：在任务 `awaiting_outline` 阶段支持编辑分章大纲并调用 `POST /api/storyagents/tasks/{id}/outline` 保存草稿，刷新后恢复；通过 `POST /api/storyagents/tasks/{id}/approve-outline` 确认进入正文生成
- **单章重写与行级 Diff**：调用 `POST /api/storyagents/stories/{id}/chapters/{index}/rewrite` 预览重写结果与逐行 Diff，确认后通过 `.../rewrite/accept` 写盘
- **服务端锁章与单章回滚**：通过 `POST /api/storyagents/stories/{id}/chapters/{index}/lock` 锁定/解锁章节（拦截所有受保护改写返回 `409 chapter_locked`），并支持通过 `POST /api/storyagents/stories/{id}/chapters/{index}/rollback` 恢复上一版

## 前端检查与测试

需安装 Node.js 22+：

```bash
node --check h5/sse.js
node --check h5/studio_state.js
node --check h5/app.js
node --test tests/frontend/*.test.js
```
