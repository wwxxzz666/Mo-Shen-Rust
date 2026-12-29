# 墨神 Mo-Shen-Rust

<p align="center">
  <strong>v1.0.0 · 基于 Rust（Tokio + Axum）的独立多智能体小说创作工作台（单二进制内嵌 H5）</strong><br>
  <sub>三栏章节目录与检查器 · 确认前可编辑大纲 · 单章重写行级 Diff 对比 · 服务端锁章与单章回滚 · 7 个专职 AI 智能体协作</sub>
</p>

<p align="center">
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-1.89+-dea584?logo=rust&logoColor=white" alt="Rust"></a>
  <img src="https://img.shields.io/badge/version-v1.0.0-blue" alt="Version">
  <img src="https://img.shields.io/badge/Runtime-Tokio%20%2B%20Axum-009688" alt="Tokio + Axum">
  <img src="https://img.shields.io/badge/Frontend-Embedded%20H5%20(rust--embed)-7952b3" alt="Embedded H5">
  <img src="https://img.shields.io/badge/LLM-DeepSeek%20%7C%20OpenAI%20%7C%20Claude%20%7C%20Gemini-ff6b6b" alt="LLM">
  <img src="https://img.shields.io/badge/Platform-Web%20%7C%20CLI-blue" alt="Platform">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MITNC--1.0-red.svg" alt="License: MITNC-1.0"></a>
  <a href="https://github.com/wwxxzz666/Mo-Shen-Rust/stargazers"><img src="https://img.shields.io/github/stars/wwxxzz666/Mo-Shen-Rust?style=social" alt="Stars"></a>
</p>

<p align="center">
  <a href="#-v100-核心能力"><b>🆕 v1.0 特性</b></a> ·
  <a href="#-界面预览"><b>📸 预览</b></a> ·
  <a href="#-快速开始"><b>🚀 快速开始</b></a> ·
  <a href="#-智能体流水线与架构"><b>🤖 架构</b></a> ·
  <a href="#-路线图"><b>🗺️ 路线图</b></a> ·
  <a href="README_EN.md"><b>🌐 English</b></a>
</p>

---

> **墨神 Mo-Shen-Rust** 是 [Mo-Shen](https://github.com/wwxxzz666/Mo-Shen) 的**独立 Rust 版本**（仓库地址：`https://github.com/wwxxzz666/Mo-Shen-Rust`），使用 **Rust（Tokio + Axum + Reqwest）** 完整实现多智能体小说编排引擎、HTTP/SSE 服务、后台任务管理与 CLI，并通过 `rust-embed` 将 H5 Web 工作台内嵌进**单个原生二进制**（无 Python 运行时依赖，不含 `miniprogram/`）。
>
> `v1.0.0` 完整对齐 Python 版 `Mo-Shen v2.1` 的 Web 端章节级可控编辑能力：把「写小说」拆成 **策划 → 世界观 → 角色 → 可编辑大纲确认 → 写作 → 审校 → 总编** 的专业流水线，并支持三栏工作台、单章重写 Diff 预览、服务端强制锁章与单章上一版回滚。
>
> 🏷️ 当前版本：`v1.0.0` · ⚡ 单二进制 / Docker 极速部署见下方

---

## 📸 界面预览

![墨神首页，可选择灵感工坊、故事工坊或长篇工坊](docs/assets/homepage-v2.0.3.png)

以下截图使用示例故事《雾港来电》，展示从构思到成稿的过程。

<details>
<summary>故事工坊 · 写下故事需求，预览试写风格</summary>

![故事工坊 · 写下故事需求，预览试写风格](docs/assets/studio-v2.0.3.png)

</details>

<details>
<summary>大纲确认 · 查看各章情节和智能体协作记录</summary>

![大纲确认 · 查看各章情节和智能体协作记录](docs/assets/outline.png)

</details>

<details>
<summary>正文编辑 · 选中段落，直接修改、重写或润色</summary>

![正文编辑 · 选中段落，直接修改、重写或润色](docs/assets/edit.png)

</details>

<details>
<summary>创作历史 · 查看、续写和导出已保存的作品</summary>

![创作历史 · 查看、续写和导出已保存的作品](docs/assets/history.png)

</details>

---

## 🆕 v1.0.0 核心能力

`Mo-Shen-Rust v1.0.0` 将完整的 Web 创作与章节级可控编辑能力整合进单一 Rust 原生服务：

- **🤖 7 智能体协作流水线与三档工坊**：
  - 流水线：`Planner → Worldbuilder → Character Designer → Outline Agent → Chapter Writer → Continuity Reviewer → Showrunner`
  - 三工坊：`quick`（灵感工坊）/ `standard`（故事工坊）/ `deep`（长篇工坊），支持 200 字风格试写确认、试写风格继承、每章目标字数控制（300–5000）与续写上下文衔接
- **🖥️ 三栏 Web 工作台与移动端抽屉**：
  - 桌面端为「左侧章节目录（含锁定标记与历史版本提示）+ 中间正文阅读/选区编辑区 + 右侧按需展开的检查器（`大纲` / `重写与对比` / `版本记录`）」三栏布局
  - `<= 900px` 窄屏自动切换为可收放章节抽屉，保持阅读宽度无横向溢出；Agent 节点过程默认收敛在「协作详情」
- **📋 确认前可编辑分章大纲**：
  - 故事工坊与长篇工坊在 `Outline Agent` 产出后暂停等待确认，支持分章要点与 Markdown 编辑，并通过 `POST /api/storyagents/tasks/{id}/outline` 持久化草稿，页面刷新后仍保持待确认与最新草稿
  - 通过 `POST /api/storyagents/tasks/{id}/approve-outline` 确认后，将同步后的大纲与分章要点直接注入后续 `Chapter Writer`
- **✍️ 单章重写与行级 Diff 对比**：
  - 新增 `POST /api/storyagents/stories/{id}/chapters/{index}/rewrite` 生成单章重写预览（仅预览不落盘），携带世界观/角色设定、前文摘要、上一章章尾与作者风格引导，并返回受影响的后续章节提示
  - 前端提供逐行 Diff 预览与放弃/确认入口；显式点击接受后调用 `POST /api/storyagents/stories/{id}/chapters/{index}/rewrite/accept` 原子替换目标章节
- **🔒 服务端强制锁章**：
  - 新增 `POST /api/storyagents/stories/{id}/chapters/{index}/lock` 持久化章节锁定状态
  - 对已锁定章节执行 `PATCH`、`POST /api/storyagents/edit`、`rewrite`、`rewrite/accept` 或 `rollback` 时，服务端统一拦截并返回 `409 chapter_locked`，解锁后恢复编辑
- **⏪ 单章上一版回滚**：
  - 接受单章重写或 `PATCH` 改稿前自动保留该章上一版快照；通过 `POST /api/storyagents/stories/{id}/chapters/{index}/rollback` 一键恢复单章正文、摘要与全文手稿，其余章节逐字不变
- **🛡️ 安全与并发加固**：
  - Story ID 路径遍历与 Windows 保留设备名防护、`/h5/` 静态路径边界校验、原子写盘与唯一文件名预留、UTF-8 BOM 兼容
  - 单故事写锁（Write Lease）、乐观并发校验、服务端固定 `backend_url`
  - SSE 客户端断开与任务取消清理、终态任务 TTL（2 小时）/ 数量上限淘汰

更多版本细节见 [RELEASE_NOTES.md](RELEASE_NOTES.md)。

---

## ✨ 为什么选择 Mo-Shen-Rust

1. **多个专职 Agent 接力**，而不是单模型一把梭  
2. **Rust 原生单二进制部署** — 无需安装 Python / pip / uv，编译产物内嵌完整 H5 前端资源  
3. **源码开放（MITNC-1.0）、模型自选、可自托管部署**；作品 JSON 存档留在你自己的机器上（搭配本地模型如 Ollama 时数据完全本地留存；调用云端 API 时会向所选模型商发送创作上下文）  

| 能力 | 墨神 Mo-Shen-Rust | NovelAI / Sudowrite | 直接用 ChatGPT |
| :--- | :---: | :---: | :---: |
| 免费可用（Source-available） | ✅ MITNC-1.0 | ❌ 订阅制 | ❌ 付费 |
| 多 Agent 分工协作 | ✅ 7 个专职 Agent | ❌ 单模型 | ❌ 单轮对话 |
| 编排与运行时 | ✅ Rust 原生（Tokio + Axum 单二进制） | — | — |
| 章节级可控编辑 | ✅ 大纲编辑 / 单章重写 Diff / 锁章 / 回滚 | ⚠️ 有限 | ❌ |
| 模型自由选择 | ✅ DeepSeek / 通义 / Claude / GPT / Gemini / Ollama | ❌ 锁定单一模型 | ⚠️ 单家 |
| 自托管部署（本地模型数据不出门） | ✅ | ❌ | ❌ |
| 项目化管理（持久化 / 续写 / 导出） | ✅ | ✅ | ❌ |

---

## 🤖 智能体流水线与架构

7 个专职 Agent 组成可持续推进的创作链路；按所选**工坊模式**自动启用或跳过进阶环节：

```mermaid
flowchart LR
    P["🧭 Planner<br/>策划"] --> W["🌍 Worldbuilder<br/>世界观"]
    W --> C["👤 Character<br/>角色设计"]
    C --> O["📋 Outline<br/>大纲（可编辑确认）"]
    O --> CW["✍️ Chapter Writer<br/>章节写作"]
    CW --> R["🔍 Continuity Reviewer<br/>连续性审校"]
    R --> S["🎬 Showrunner<br/>总编归档"]
    S -. 续写下一章 .-> CW

    classDef optional fill:#fff3cd,stroke:#ffc107,stroke-dasharray: 5 5;
    class W,C,R optional;
```

> 🟡 黄色虚线节点为进阶环节，仅在更高工作流模式下启用。

### 三档工坊模式

| 模式 | 工坊名称 | 流程 | 适合场景 |
| :--- | :--- | :--- | :--- |
| ⚡ `quick` | 灵感工坊 | Planner → Outline → Chapter Writer → Showrunner | 试题材、试风格、快速出初稿 |
| 🎯 `standard` | 故事工坊 | + Worldbuilder + Character Designer（支持大纲编辑确认） | 中篇 / 连载，需要完整设定与大纲掌控 |
| 💎 `deep` | 长篇工坊 | + Continuity Reviewer，提高修订轮次（支持大纲编辑确认） | 长篇、伏笔密集、人设一致性要求高 |

### 技术架构

```mermaid
flowchart TB
    Client["Web H5（rust-embed 内嵌） / CLI / API 调用方"]
    Server["Axum HTTP / SSE Server<br/>（任务状态机 · 写锁 · 锁章校验 · 原子存档）"]
    Workflow["StoryWorkflow<br/>（Rust 原生异步编排与可暂停状态机）"]
    Roles["7 RoleAgents<br/>Planner / Worldbuilder / Character / Outline / Writer / Reviewer / Showrunner"]
    Editor["StoryEditor & ChapterRewriter<br/>（选区润色 / 单章重写 Diff）"]
    Storage["JSON Story Storage<br/>（stories/*.json · 上一版快照 · 锁定状态）"]

    Client -->|HTTP / SSE| Server
    Server --> Workflow
    Server --> Editor
    Workflow --> Roles
    Server --> Storage
```

---

## 🚀 快速开始

### 1. Docker 部署（推荐云服务器）

仓库自带多阶段 `Dockerfile`（基于 `rust:1.89-slim-bookworm` 构建，运行镜像为 `debian:bookworm-slim`），只打包单个 `storyagents` 二进制与 CA 证书：

```bash
docker build -t mo-shen-rust .
docker run -d \
  --name mo-shen-rust \
  --restart unless-stopped \
  -p 8000:8000 \
  -e DEEPSEEK_API_KEY="你的API_KEY" \
  -v mo-shen-stories:/app/stories \
  mo-shen-rust
```

访问 `http://服务器公网IP:8000/h5/`。生产环境建议前置 HTTPS 反向代理并配置访问控制。

### 2. 从源码编译安装

需要 **Rust 1.89+**（可通过 [rustup](https://rustup.rs/) 安装）：

```bash
git clone https://github.com/wwxxzz666/Mo-Shen-Rust.git
cd Mo-Shen-Rust
cargo build --release --locked
```

编译产物 `target/release/storyagents` 已通过 `rust-embed` 内嵌 `h5/` 静态资源，可单文件分发运行。

### 3. 配置模型与环境变量

在项目根目录创建 `.env`（或直接导出环境变量），填入任一供应商 API Key：

```env
DEEPSEEK_API_KEY=sk-xxxx
# 或 OPENAI_API_KEY / ANTHROPIC_API_KEY / GOOGLE_API_KEY 等
```

#### 支持的模型供应商

| Provider (`STORYAGENTS_LLM_PROVIDER`) | API Key 环境变量 | 默认 Base URL / 协议 |
| :--- | :--- | :--- |
| `deepseek`（默认） | `DEEPSEEK_API_KEY` | `https://api.deepseek.com` |
| `openai` | `OPENAI_API_KEY` | `https://api.openai.com/v1` |
| `anthropic` | `ANTHROPIC_API_KEY` | Anthropic Messages API |
| `google` | `GOOGLE_API_KEY` | Google Gemini API |
| `qwen` / `qwen-cn` | `DASHSCOPE_API_KEY` / `DASHSCOPE_CN_API_KEY` | 阿里云 DashScope 兼容接口 |
| `glm` / `glm-cn` | `ZHIPU_API_KEY` / `ZHIPU_CN_API_KEY` | 智谱开放平台兼容接口 |
| `minimax` / `minimax-cn` | `MINIMAX_API_KEY` / `MINIMAX_CN_API_KEY` | MiniMax 兼容接口 |
| `xai` | `XAI_API_KEY` | `https://api.x.ai/v1` |
| `openrouter` | `OPENROUTER_API_KEY` | `https://openrouter.ai/api/v1` |
| `ollama` | 无需 Key（可选 `OLLAMA_BASE_URL`） | `http://localhost:11434/v1` |

#### 常用运行时环境变量

```env
STORYAGENTS_LLM_PROVIDER=deepseek        # 模型供应商
STORYAGENTS_DEEP_THINK_LLM=deepseek-chat # 策划 / 大纲 / 总编模型
STORYAGENTS_QUICK_THINK_LLM=deepseek-chat# 写作 / 审校 / 编辑模型
STORYAGENTS_LLM_BACKEND_URL=             # 可选：自定义兼容网关 URL（服务端固定使用）
STORYAGENTS_WORKFLOW_MODE=standard       # quick / standard / deep
STORYAGENTS_TARGET_CHAPTERS=3            # 默认目标章节数（>= 1）
STORYAGENTS_TARGET_CHAPTER_LENGTH=1500   # 默认每章目标长度（300-5000）
STORYAGENTS_OUTPUT_LANGUAGE=Chinese      # 输出语言
STORYAGENTS_RESULTS_DIR=stories          # 故事存档目录
```

### 4. 启动 Web 工作台（推荐）

```bash
cargo run --release -- serve --port 8000 --mode standard
# 或直接运行编译好的单二进制：
./target/release/storyagents serve --port 8000 --mode standard
```

浏览器打开 👉 [http://127.0.0.1:8000/h5/](http://127.0.0.1:8000/h5/)

> 前端开发时如需直接读取磁盘上的 `h5/` 修改而不重新编译二进制，可附加 `--h5-dir h5` 参数。

### 5. 命令行直接生成（CLI）

```bash
cargo run --release -- draft \
  --prompt "写一个发生在海上记忆之城的悬疑故事" \
  --chapters 3 \
  --chapter-length 1500 \
  --mode deep
```

---

## 🧪 测试与校验

运行以下命令验证 Rust 后端与 H5 前端状态逻辑：

```bash
# 格式与静态检查
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings

# Rust 单元与集成测试
cargo test --locked

# 构建 Release 单二进制
cargo build --release --locked

# 前端语法与契约测试（需 Node.js 22+）
node --check h5/sse.js
node --check h5/studio_state.js
node --check h5/app.js
node --test tests/frontend/*.test.js
```

---

## 🏗️ 项目结构

```text
Mo-Shen-Rust/
├─ Cargo.toml                  # Rust crate 与依赖配置（二进制名 storyagents）
├─ Cargo.lock                  # 锁定依赖版本
├─ Dockerfile                  # rust:1.89-slim-bookworm 多阶段构建镜像
├─ .github/workflows/ci.yml    # GitHub Actions：Rust fmt/clippy/test/build + Node 22 前端检查
├─ src/
│  ├─ main.rs                  # Clap CLI（draft / serve）
│  ├─ config.rs                # 环境变量配置、工坊限制、参考作家风格
│  ├─ api_key_env.rs           # 多厂商 API Key 环境变量映射
│  ├─ schemas.rs               # 结构化输出 Schema（serde + schemars）与渲染器
│  ├─ formatting.rs            # 正文归一化、手稿渲染、摘要提取、UTF-8 安全截断
│  ├─ prompts.rs               # 角色 Prompt 构建器与试写风格特征提取
│  ├─ llm.rs                   # 统一异步 ChatModel（OpenAI 兼容 / DeepSeek / Anthropic / Gemini）
│  ├─ storage.rs               # JSON 存档原子读写、路径校验、版本快照与续写合并
│  ├─ orchestration/           # 7-Agent 多智能体编排与局部编辑
│  │  ├─ state.rs              #   共享故事工作区 StoryState
│  │  ├─ routing.rs            #   审校修订与章节推进条件路由
│  │  ├─ roles.rs              #   7 类专职创作 Agent
│  │  ├─ workflow.rs           #   可暂停/流式多智能体流水线
│  │  └─ editor.rs             #   局部改写 / 扩写 / 精简 / 润色
│  └─ server/                  # Axum HTTP/SSE 服务端
│     ├─ mod.rs                #   路由、CORS、RuntimeFactory
│     ├─ task.rs               #   后台任务状态机、大纲确认、写锁、终端任务 TTL 淘汰
│     └─ handlers.rs           #   API 接口、锁章/重写/回滚处理与 rust-embed 内嵌 H5
├─ h5/                         # Web 工作台静态资源（编译时内嵌至二进制）
├─ tests/                      # Rust 流程/服务端集成测试 + 前端契约测试
├─ docs/assets/                # 界面预览截图
├─ PRODUCT_ROADMAP.md
└─ RELEASE_NOTES.md
```

---

## 🗺️ 路线图

项目与 [Mo-Shen](https://github.com/wwxxzz666/Mo-Shen) 保持 Web 产品路线对齐（详见 [PRODUCT_ROADMAP.md](PRODUCT_ROADMAP.md)）：

- ✅ **v1.0.0 独立 Rust 版发布**：Tokio + Axum 单二进制内嵌 H5，完整对齐 `Mo-Shen v2.1` Web 章节级控制
- ✅ 三档工坊（`quick` / `standard` / `deep`）、200 字风格试写与继承、逐章流式生成与续写合并
- ✅ 确认前可编辑分章大纲、单章重写行级 Diff 对比、服务端强制锁章、单章上一版回滚
- ✅ 路径校验、原子写盘、写锁、SSE 断连防护与任务生命周期淘汰
- 🔜 **故事记忆面板**：角色卡 / 世界规则 / 时间线 / 伏笔追踪与改稿过期提醒
- 🔜 **导入已有稿件**：导入 TXT / Markdown 自动分章校对并续写
- 🔜 **模型组合与用量对比**：按节点配模型，记录真实耗时与 Token 用量

> 想要某个功能？欢迎 [提 Issue](https://github.com/wwxxzz666/Mo-Shen-Rust/issues) 👋

---

## 🤝 参与贡献

- 🐛 发现 Bug → [提 Issue](https://github.com/wwxxzz666/Mo-Shen-Rust/issues)  
- 💡 有新想法 → 在 Issue 里描述提案  
- 🔧 想写代码 → Fork → 新建分支 → 提 PR  

如果墨神对你有帮助，点个 ⭐ Star 是对作者最大的鼓励～

---

## 📄 License

[MITNC-1.0](LICENSE) © 2026 wwxxzz666

声明与批量迁移脚本见 [知识需要公开化](https://github.com/wwxxzz666/open-knowledge-mitnc)。

**Mo-Shen-Rust** 基于 Rust（[Tokio](https://tokio.rs/) / [Axum](https://github.com/tokio-rs/axum) / Reqwest / `rust-embed`）构建；Python AgentScope 版见 [Mo-Shen](https://github.com/wwxxzz666/Mo-Shen)。
