//! Local prose editor for rewrite / expand / compress / polish operations.

use crate::error::{AppError, AppResult};
use crate::formatting::{normalize_chapter_text, summarize_chapter_fallback};
use crate::llm::{schema_for_inline, DynChatModel};
use crate::prompts::{
    editor_prompt, rewrite_chapter_prompt, role_system_prompt, ChapterRewriteParams,
};
use crate::schemas::{ChapterRewriteResult, EditResult};

pub const VALID_EDIT_ACTIONS: [&str; 4] = ["rewrite", "expand", "compress", "polish"];

pub struct StoryEditor {
    model: DynChatModel,
}

impl StoryEditor {
    pub fn new(model: DynChatModel) -> Self {
        Self { model }
    }

    pub async fn edit(
        &self,
        text: &str,
        action: &str,
        context: &str,
        instruction: &str,
    ) -> AppResult<EditResult> {
        if !VALID_EDIT_ACTIONS.contains(&action) {
            return Err(AppError::Validation(format!(
                "Invalid action. Must be one of: {}",
                VALID_EDIT_ACTIONS.join(", ")
            )));
        }

        let prompt = editor_prompt(text, action, context, instruction);
        let system_prompt = role_system_prompt("Editor");
        let schema = schema_for_inline::<EditResult>()?;

        let fallback = |content: String| -> AppResult<EditResult> {
            if content.trim().is_empty() {
                return Err(AppError::Workflow(
                    "Editor fallback returned empty text.".to_string(),
                ));
            }
            Ok(EditResult {
                edited_text: content,
                changes_summary: format!("已完成{action}操作。"),
            })
        };

        match self
            .model
            .generate_structured_json(system_prompt, &prompt, "EditResult", &schema)
            .await
        {
            Ok(val) => match serde_json::from_value::<EditResult>(val) {
                Ok(mut res) => {
                    if res.changes_summary.trim().is_empty() {
                        res.changes_summary = format!("已完成{action}操作。");
                    }
                    Ok(res)
                }
                Err(_) => {
                    let content = self.model.generate(system_prompt, &prompt).await?;
                    fallback(content)
                }
            },
            Err(AppError::StructuredOutput(_)) => {
                let content = self.model.generate(system_prompt, &prompt).await?;
                fallback(content)
            }
            Err(err) => Err(err),
        }
    }
}

pub struct ChapterRewriter {
    model: DynChatModel,
}

impl ChapterRewriter {
    pub fn new(model: DynChatModel) -> Self {
        Self { model }
    }

    pub async fn rewrite(
        &self,
        params: &ChapterRewriteParams<'_>,
    ) -> AppResult<ChapterRewriteResult> {
        let prompt = rewrite_chapter_prompt(params);
        let system_prompt = role_system_prompt("Chapter Rewriter");
        let schema = schema_for_inline::<ChapterRewriteResult>()?;
        let default_changes = format!("已完成第{}章重写。", params.chapter_index);

        let fallback = |content: String| -> AppResult<ChapterRewriteResult> {
            let rewritten = normalize_chapter_text(&content);
            if rewritten.is_empty() {
                return Err(AppError::Workflow(
                    "Chapter rewriter returned empty text.".to_string(),
                ));
            }
            let chapter_summary = summarize_chapter_fallback(&rewritten, 360);
            Ok(ChapterRewriteResult {
                rewritten_text: rewritten,
                changes_summary: default_changes.clone(),
                chapter_summary,
            })
        };

        match self
            .model
            .generate_structured_json(system_prompt, &prompt, "ChapterRewriteResult", &schema)
            .await
        {
            Ok(val) => match serde_json::from_value::<ChapterRewriteResult>(val) {
                Ok(mut res) => {
                    res.rewritten_text = normalize_chapter_text(&res.rewritten_text);
                    if res.rewritten_text.is_empty() {
                        let content = self.model.generate(system_prompt, &prompt).await?;
                        return fallback(content);
                    }
                    res.changes_summary = if res.changes_summary.trim().is_empty() {
                        default_changes.clone()
                    } else {
                        res.changes_summary.trim().to_string()
                    };
                    res.chapter_summary = if res.chapter_summary.trim().is_empty() {
                        summarize_chapter_fallback(&res.rewritten_text, 360)
                    } else {
                        res.chapter_summary.trim().to_string()
                    };
                    Ok(res)
                }
                Err(_) => {
                    let content = self.model.generate(system_prompt, &prompt).await?;
                    fallback(content)
                }
            },
            Err(AppError::StructuredOutput(_)) => {
                let content = self.model.generate(system_prompt, &prompt).await?;
                fallback(content)
            }
            Err(err) => Err(err),
        }
    }
}
