# Release Notes

## 2026-12-29 · v1.0.0

**Mo-Shen-Rust v1.0.0** 正式作为独立 Rust 仓库发布，以 **Tokio + Axum + Reqwest + `rust-embed`** 单原生二进制完整交付对齐 `Mo-Shen v2.1` 的 Web 多智能体创作与章节级可控编辑能力（无 Python 运行时依赖，不含 `miniprogram/`）。

### 独立 Rust 架构与单二进制交付

- **Rust 原生异步编排引擎**：`src/orchestration/` 实现 7 个专职创作 Agent（`Planner → Worldbuilder → Character Designer → Outline Agent → Chapter Writer → Continuity Reviewer → Showrunner`）及 `quick` / `standard` / `deep` 三档工坊流水线
- **单二进制内嵌 H5**：`Axum` 服务通过 `rust-embed` 将 `h5/`（排除 `README.md`）编译进 `storyagents` 可执行文件，并保留 `--h5-dir` 本地开发热覆盖参数
- **多厂商异步模型客户端**：`src/llm.rs` 统一支持 DeepSeek、OpenAI、Anthropic、Google Gemini、通义千问、智谱 GLM、MiniMax、xAI、OpenRouter 与 Ollama
- **容器化构建**：提供基于 `rust:1.89-slim-bookworm` + `debian:bookworm-slim` 的多阶段 `Dockerfile`

### Web 章节级可控编辑（对齐 Mo-Shen v2.1）

- **三栏工作台与移动端抽屉**：桌面端提供「章节目录 + 正文阅读/选区编辑 + 右侧检查器（`大纲` / `重写与对比` / `版本记录`）」三栏布局；`<= 900px` 窄屏切换为可收放章节抽屉，保证正文阅读宽度
- **确认前可编辑分章大纲**：新增 `POST /api/storyagents/tasks/{id}/outline` 与 `approve-outline` 协调机制，大纲确认关口支持分章要点与 Markdown 编辑、刷新持久化恢复，并将确认后的章节要点直接注入 `Chapter Writer`
- **单章重写与行级 Diff 对比**：新增 `POST /api/storyagents/stories/{id}/chapters/{index}/rewrite`（仅预览不落盘，提供逐行 Diff 与受影响后续章节提示）及 `POST .../rewrite/accept` 原子替换目标章节
- **服务端强制锁章**：新增 `POST /api/storyagents/stories/{id}/chapters/{index}/lock` 持久化 `locked_chapters`，在 `PATCH`、`POST /api/storyagents/edit`、`rewrite`、`rewrite/accept`、`rollback` 全面校验并返回 `409 chapter_locked`
- **单章上一版回滚**：改稿或接受单章重写前自动保存该章上一版快照，支持通过 `POST /api/storyagents/stories/{id}/chapters/{index}/rollback` 同步恢复单章正文、摘要与全文手稿，其余章节保持逐字不变

### 安全、并发与生命周期加固

- Story ID 路径遍历与 Windows 保留设备名校验、`/h5/` 静态资源边界检查
- 原子写盘、唯一文件名预留与 UTF-8 BOM 兼容
- 单故事写锁（Write Lease）、乐观并发冲突校验与服务端固定 `backend_url`
- SSE 客户端断连/取消清理及终态任务 TTL（2 小时 / 200 上限）自动淘汰

### 校验命令

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release --locked
node --check h5/sse.js && node --check h5/studio_state.js && node --check h5/app.js
node --test tests/frontend/*.test.js
```

---

## 历史背景（来自上游 Mo-Shen 演进脉络）

> `Mo-Shen-Rust` 继承自上游 [Mo-Shen](https://github.com/wwxxzz666/Mo-Shen) 的产品设计与核心演进：
> - **v2.0.3**：试写风格继承、章节摘要归档与章末反转保留、章节编号修复、大纲确认与刷新恢复、Web 暂停入口可见性修复
> - **v2.0.2**：灵感/故事/长篇三工坊拆分、200 字风格试写、大纲确认关口与后台任务恢复
> - **v2.0.1**：每章目标字数控制（300–5000，续写自动继承）
