# Mo-Shen-Rust (墨神 Rust 版)

<p align="center">
  <strong>v1.0.0 · Standalone Multi-Agent Novel Workbench in Rust (Tokio + Axum + Embedded H5)</strong><br>
  <sub>3-column chapter workbench · editable outline checkpoint · single-chapter rewrite diff · server-enforced locks & rollback · 7 specialized AI agents</sub>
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
  <a href="#-whats-new-in-v100"><b>🆕 v1.0.0 Features</b></a> ·
  <a href="#-preview"><b>📸 Preview</b></a> ·
  <a href="#-quick-start"><b>🚀 Quick Start</b></a> ·
  <a href="#-agent-pipeline--architecture"><b>🤖 Architecture</b></a> ·
  <a href="#-roadmap"><b>🗺️ Roadmap</b></a> ·
  <a href="README.md"><b>🇨🇳 简体中文</b></a>
</p>

---

> **Mo-Shen-Rust** is the **standalone Rust edition** of [Mo-Shen](https://github.com/wwxxzz666/Mo-Shen) (repository: `https://github.com/wwxxzz666/Mo-Shen-Rust`). Built with **Rust (Tokio + Axum + Reqwest)**, it compiles the multi-agent orchestration engine, HTTP/SSE server, background task manager, CLI, and `rust-embed` H5 Web studio into a **single native binary** with zero Python runtime dependency (and no `miniprogram/`).
>
> `v1.0.0` brings full parity with `Mo-Shen v2.1` Web chapter-level controls: a 7-agent pipeline (**Planning → Worldbuilding → Characters → Editable Outline → Writing → Review → Showrunning**), 3-column workbench, single-chapter rewrite with line-level diff preview, server-enforced chapter locking, and single-chapter previous-version rollback.
>
> 🏷️ Version: `v1.0.0` · ⚡ Single native binary & Docker ready

---

## 📸 Preview

![Mo-Shen home with three writing modes](docs/assets/homepage-v2.0.3.png)

These screenshots follow a sample story, *A Call from Fog Harbor*, from premise to manuscript.

<details>
<summary>Story studio · Describe the story and preview the writing style</summary>

![Story studio · Describe the story and preview the writing style](docs/assets/studio-v2.0.3.png)

</details>

<details>
<summary>Outline review · Check the chapter plan and agent activity</summary>

![Outline review · Check the chapter plan and agent activity](docs/assets/outline.png)

</details>

<details>
<summary>Manuscript editor · Select text to edit, rewrite, or polish</summary>

![Manuscript editor · Select text to edit, rewrite, or polish](docs/assets/edit.png)

</details>

<details>
<summary>History · Reopen, continue, or export a saved story</summary>

![History · Reopen, continue, or export a saved story](docs/assets/history.png)

</details>

---

## 🆕 What's New in v1.0.0

`Mo-Shen-Rust v1.0.0` delivers the complete multi-agent Web workbench and chapter-level controls inside one native Rust executable:

- **🤖 7-Agent Pipeline & 3 Workshops**:
  - Pipeline: `Planner → Worldbuilder → Character Designer → Outline Agent → Chapter Writer → Continuity Reviewer → Showrunner`
  - Workshops: `quick` / `standard` / `deep`, with 200-char style preview confirmation, style inheritance, configurable chapter length (`300–5000`), and context-preserving continuation
- **🖥️ 3-Column Web Workbench & Mobile Drawer**:
  - Desktop layout with left chapter directory (lock badges + previous-version indicators), center manuscript reader & selection editor, and on-demand right inspector (`Outline` / `Rewrite & Diff` / `Versions`)
  - Responsive chapter drawer on viewports `<= 900px` keeping comfortable reading width without horizontal overflow; agent telemetry tucked inside collaboration details
- **📋 Editable Chapter Outline Before Confirmation**:
  - `standard` and `deep` workshops pause after `Outline Agent` for user review; `POST /api/storyagents/tasks/{id}/outline` saves draft edits across page refreshes
  - `POST /api/storyagents/tasks/{id}/approve-outline` commits the confirmed outline and injects synced chapter beats directly into `Chapter Writer`
- **✍️ Single-Chapter Rewrite with Line-Level Diff Preview**:
  - `POST /api/storyagents/stories/{id}/chapters/{index}/rewrite` generates a non-destructive preview using canon context, prior summaries, previous chapter ending, and author style guidance, returning affected-later-chapter hints
  - Line-level diff viewer in the inspector; disk is updated only upon explicit `POST /api/storyagents/stories/{id}/chapters/{index}/rewrite/accept`
- **🔒 Server-Enforced Chapter Locking**:
  - `POST /api/storyagents/stories/{id}/chapters/{index}/lock` persists `locked_chapters`
  - Mutations to locked chapters are rejected with `409 chapter_locked` across `PATCH`, `POST /api/storyagents/edit`, `rewrite`, `rewrite/accept`, and `rollback`
- **⏪ Single-Chapter Previous-Version Rollback**:
  - Accepting a rewrite or `PATCH` edit snapshots the prior chapter version; `POST /api/storyagents/stories/{id}/chapters/{index}/rollback` restores chapter text, summary, and `final_manuscript` while keeping all other chapters verbatim
- **🛡️ Security & Concurrency Hardening**:
  - Path traversal & Windows reserved device name guards (`validate_story_id`), `/h5/` boundary checks, atomic saves with unique file reservation, UTF-8 BOM support
  - Per-story write leases, optimistic concurrency checks, server-pinned `backend_url`
  - Clean SSE disconnect handling and terminal task TTL (`2h` / `200` cap) pruning

See [RELEASE_NOTES.md](RELEASE_NOTES.md) for full details.

---

## ✨ Why Mo-Shen-Rust

1. **Multiple specialized agents in relay**, not one model for everything  
2. **Single native Rust binary** — no Python, pip, or uv required; H5 assets are compiled right into the binary via `rust-embed`  
3. **Source-available (MITNC-1.0), model-agnostic, self-hostable** — stories stay on your own machine (fully local with local models such as Ollama; cloud LLM APIs receive generation context from your chosen provider)  

| Capability | Mo-Shen-Rust | NovelAI / Sudowrite | Plain ChatGPT |
| :--- | :---: | :---: | :---: |
| Free & source-available | ✅ MITNC-1.0 | ❌ Subscription | ❌ Paid |
| Multi-agent collaboration | ✅ 7 agents | ❌ Single model | ❌ Single turn |
| Runtime & deployment | ✅ Rust native (Tokio + Axum single binary) | — | — |
| Chapter-level controls | ✅ Editable outline / rewrite diff / lock / rollback | ⚠️ Limited | ❌ |
| Model choice | ✅ DeepSeek / Qwen / Claude / GPT / Gemini / Ollama | ❌ Locked | ⚠️ One vendor |
| Self-host (local data with local models) | ✅ | ❌ | ❌ |
| Project management | ✅ Persist / continue / export | ✅ | ❌ |

---

## 🤖 Agent Pipeline & Architecture

```mermaid
flowchart LR
    P["🧭 Planner"] --> W["🌍 Worldbuilder"]
    W --> C["👤 Character Designer"]
    C --> O["📋 Outline Agent<br/>(Editable Gate)"]
    O --> CW["✍️ Chapter Writer"]
    CW --> R["🔍 Continuity Reviewer"]
    R --> S["🎬 Showrunner"]
    S -. next chapter .-> CW

    classDef optional fill:#fff3cd,stroke:#ffc107,stroke-dasharray: 5 5;
    class W,C,R optional;
```

> 🟡 Yellow dashed nodes are advanced stages enabled in higher workflow modes.

| Mode | Workshop | Flow | Best for |
| :--- | :--- | :--- | :--- |
| ⚡ `quick` | Inspiration | Planner → Outline → Chapter Writer → Showrunner | Fast drafts & premise tests |
| 🎯 `standard` | Story | + Worldbuilder + Character Designer (editable outline gate) | Mid-length / serials |
| 💎 `deep` | Long-form | + Continuity Reviewer, higher revision rounds (editable outline gate) | Long-form consistency |

### System Architecture

```mermaid
flowchart TB
    Client["Embedded H5 Web Studio / CLI / API Clients"]
    Server["Axum HTTP / SSE Server<br/>(Task Registry · Write Leases · Lock Enforcement · Atomic Storage)"]
    Workflow["StoryWorkflow<br/>(Rust Native Async Orchestration & Pausable Pipeline)"]
    Roles["7 RoleAgents<br/>Planner / Worldbuilder / Character / Outline / Writer / Reviewer / Showrunner"]
    Editor["StoryEditor & ChapterRewriter<br/>(Selection Polish / Chapter Rewrite Diff)"]
    Storage["JSON Story Archive<br/>(stories/*.json · Previous Snapshots · Locks)"]

    Client -->|HTTP / SSE| Server
    Server --> Workflow
    Server --> Editor
    Workflow --> Roles
    Server --> Storage
```

---

## 🚀 Quick Start

### 1. Docker (Recommended for Servers)

Multi-stage `Dockerfile` builds with `rust:1.89-slim-bookworm` and runs on `debian:bookworm-slim` with only the `storyagents` binary:

```bash
docker build -t mo-shen-rust .
docker run -d \
  --name mo-shen-rust \
  --restart unless-stopped \
  -p 8000:8000 \
  -e DEEPSEEK_API_KEY="YOUR_API_KEY" \
  -v mo-shen-stories:/app/stories \
  mo-shen-rust
```

Open `http://<your-server-ip>:8000/h5/`. For public deployments, place an HTTPS reverse proxy and access control in front of the service.

### 2. Build from Source

Requires **Rust 1.89+** ([rustup](https://rustup.rs/)):

```bash
git clone https://github.com/wwxxzz666/Mo-Shen-Rust.git
cd Mo-Shen-Rust
cargo build --release --locked
```

This produces a single binary `target/release/storyagents` with `h5/` embedded via `rust-embed`.

### 3. Configure Providers & Environment

Create `.env` in the project root with your API key:

```env
DEEPSEEK_API_KEY=sk-xxxx
# or OPENAI_API_KEY / ANTHROPIC_API_KEY / GOOGLE_API_KEY
```

#### Supported Providers

| Provider (`STORYAGENTS_LLM_PROVIDER`) | API Key Env Var | Endpoint / Protocol |
| :--- | :--- | :--- |
| `deepseek` (default) | `DEEPSEEK_API_KEY` | `https://api.deepseek.com` |
| `openai` | `OPENAI_API_KEY` | `https://api.openai.com/v1` |
| `anthropic` | `ANTHROPIC_API_KEY` | Anthropic Messages API |
| `google` | `GOOGLE_API_KEY` | Google Gemini API |
| `qwen` / `qwen-cn` | `DASHSCOPE_API_KEY` / `DASHSCOPE_CN_API_KEY` | Alibaba DashScope OpenAI-compatible |
| `glm` / `glm-cn` | `ZHIPU_API_KEY` / `ZHIPU_CN_API_KEY` | Zhipu OpenAI-compatible |
| `minimax` / `minimax-cn` | `MINIMAX_API_KEY` / `MINIMAX_CN_API_KEY` | MiniMax OpenAI-compatible |
| `xai` | `XAI_API_KEY` | `https://api.x.ai/v1` |
| `openrouter` | `OPENROUTER_API_KEY` | `https://openrouter.ai/api/v1` |
| `ollama` | None (optional `OLLAMA_BASE_URL`) | `http://localhost:11434/v1` |

#### Common Environment Variables

```env
STORYAGENTS_LLM_PROVIDER=deepseek
STORYAGENTS_DEEP_THINK_LLM=deepseek-chat
STORYAGENTS_QUICK_THINK_LLM=deepseek-chat
STORYAGENTS_LLM_BACKEND_URL=             # Optional server-pinned gateway URL
STORYAGENTS_WORKFLOW_MODE=standard       # quick / standard / deep
STORYAGENTS_TARGET_CHAPTERS=3
STORYAGENTS_TARGET_CHAPTER_LENGTH=1500
STORYAGENTS_OUTPUT_LANGUAGE=Chinese
STORYAGENTS_RESULTS_DIR=stories
```

### 4. Start the Web Workbench

```bash
cargo run --release -- serve --port 8000 --mode standard
# or run the compiled binary directly:
./target/release/storyagents serve --port 8000 --mode standard
```

Open [http://127.0.0.1:8000/h5/](http://127.0.0.1:8000/h5/)

> During frontend development, pass `--h5-dir h5` to serve live files from disk without recompiling.

### 5. Draft from CLI

```bash
cargo run --release -- draft \
  --prompt "A mystery set in a city of drowned memories" \
  --chapters 3 \
  --chapter-length 1500 \
  --mode deep
```

---

## 🧪 Verification & Tests

Run the Rust and frontend verification suite locally:

```bash
# Rust formatting & lint checks
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings

# Rust unit & integration tests
cargo test --locked

# Release build
cargo build --release --locked

# Frontend syntax & contract tests (Node.js 22+)
node --check h5/sse.js
node --check h5/studio_state.js
node --check h5/app.js
node --test tests/frontend/*.test.js
```

---

## 🏗️ Project Structure

```text
Mo-Shen-Rust/
├─ Cargo.toml                  # Rust crate manifest (binary: storyagents)
├─ Cargo.lock                  # Locked dependency graph
├─ Dockerfile                  # Multi-stage rust:1.89-slim-bookworm container build
├─ .github/workflows/ci.yml    # CI: Rust fmt/clippy/test/build + Node 22 frontend checks
├─ src/
│  ├─ main.rs                  # Clap CLI (draft / serve)
│  ├─ config.rs                # Env overrides, workshop limits, author styles
│  ├─ api_key_env.rs           # Provider API key environment mappings
│  ├─ schemas.rs               # Structured LLM output schemas & Markdown renderers
│  ├─ formatting.rs            # Prose normalization, manuscript rendering, summaries
│  ├─ prompts.rs               # Role prompt builders & style profile analyzer
│  ├─ llm.rs                   # Async multi-provider LLM client
│  ├─ storage.rs               # Atomic JSON persistence, ID validation & merging
│  ├─ orchestration/           # 7-agent pipeline & local editor
│  └─ server/                  # Axum HTTP/SSE server, task registry & embedded H5
├─ h5/                         # Web studio assets (embedded at compile time)
├─ tests/                      # Rust integration tests & frontend contract tests
├─ docs/assets/                # UI screenshots
├─ PRODUCT_ROADMAP.md
└─ RELEASE_NOTES.md
```

---

## 🗺️ Roadmap

- ✅ **v1.0.0 standalone Rust release**: Tokio + Axum single binary with embedded H5 and full `Mo-Shen v2.1` Web chapter-level controls
- ✅ 3 workshops (`quick` / `standard` / `deep`), style preview & inheritance, streaming generation & continuation merge
- ✅ Editable outline checkpoint, single-chapter rewrite with line diff, server-enforced chapter locks, single-chapter rollback
- 🔜 **Story memory panel**: character sheets, world rules, timeline & foreshadowing tracking
- 🔜 **Import existing manuscripts**: TXT / Markdown chapter splitting & continuation
- 🔜 **Model presets & usage comparison**: per-role model routing, timing & token metrics

> Want a feature? [Open an Issue](https://github.com/wwxxzz666/Mo-Shen-Rust/issues) 👋

---

## 📄 License

[MITNC-1.0](LICENSE) © 2026 wwxxzz666

Statement & batch migration script: [open-knowledge-mitnc](https://github.com/wwxxzz666/open-knowledge-mitnc).

**Mo-Shen-Rust** is built with Rust ([Tokio](https://tokio.rs/) / [Axum](https://github.com/tokio-rs/axum) / Reqwest / `rust-embed`).  
For the Python AgentScope edition, see [Mo-Shen](https://github.com/wwxxzz666/Mo-Shen).
