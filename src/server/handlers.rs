//! HTTP and SSE route handlers matching the Mo-Shen v2.1 API contract.

use std::collections::{BTreeSet, HashMap};
use std::convert::Infallible;
use std::fs;
use std::path::{Component, Path};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use axum::body::Bytes;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::sse::{Event as SseEvent, Sse};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures_util::stream::Stream;
use rust_embed::Embed;
use serde_json::{json, Map, Value};
use tokio::sync::{mpsc, Mutex};
use tokio_stream::wrappers::ReceiverStream;

use crate::config::{
    build_request_overrides, get_author_style_guidance, normalize_target_chapter_length_value,
    normalize_workflow_mode, validate_continuation_request, validate_workshop_request,
    RequestOverrides, DEFAULT_TARGET_CHAPTER_LENGTH,
};
use crate::error::{AppError, AppResult};
use crate::formatting::{
    ensure_chapter_summaries, normalize_chapter_beats, normalize_chapter_previous_versions,
    normalize_chapter_text, normalize_locked_chapters, render_manuscript,
    summarize_chapter_fallback, take_first_chars, take_last_chars,
};
use crate::orchestration::editor::{ChapterRewriter, StoryEditor, VALID_EDIT_ACTIONS};
use crate::orchestration::state::ContinuationContext;
use crate::orchestration::workflow::{EventSink, OutlineOverride, WorkflowEvent};
use crate::prompts::{
    build_continuation_context_prompt, enrich_generation_prompt, ChapterRewriteParams,
};
use crate::storage::{
    apply_story_metadata, build_story_response_payload, list_stories, merge_story_payloads,
    read_story_file, save_new_story, validated_story_path, write_story_file,
};

use super::task::{StoryTask, StoryWriteLease};
use super::AppState;

#[derive(Embed)]
#[folder = "h5/"]
#[exclude = "README.md"]
struct EmbeddedH5;

fn json_response(status: StatusCode, body: Value) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    (status, headers, Json(body)).into_response()
}

fn error_response(status: StatusCode, message: impl Into<String>) -> Response {
    json_response(status, json!({ "error": message.into() }))
}

pub(crate) fn not_found_json() -> Response {
    error_response(StatusCode::NOT_FOUND, "Not Found")
}

fn app_error_response(err: AppError) -> Response {
    match err {
        AppError::Validation(msg) | AppError::Config(msg) => {
            error_response(StatusCode::BAD_REQUEST, msg)
        }
        AppError::NotFound(msg) => error_response(StatusCode::NOT_FOUND, msg),
        AppError::Conflict {
            message,
            code,
            current_updated_at,
            current_chapter_count,
        } => {
            let mut obj = Map::new();
            obj.insert("error".to_string(), json!(message));
            obj.insert("code".to_string(), json!(code));
            if let Some(u) = current_updated_at {
                obj.insert("current_updated_at".to_string(), json!(u));
            }
            if let Some(c) = current_chapter_count {
                obj.insert("current_chapter_count".to_string(), json!(c));
            }
            json_response(StatusCode::CONFLICT, Value::Object(obj))
        }
        AppError::Cancelled => json_response(
            StatusCode::CONFLICT,
            json!({ "error": err.to_string(), "type": err.type_name() }),
        ),
        other => json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": other.to_string(), "type": other.type_name() }),
        ),
    }
}

fn parse_json_object(body: &Bytes) -> Result<Map<String, Value>, Response> {
    if body.is_empty() {
        return Ok(Map::new());
    }
    let val: Value = serde_json::from_slice(body)
        .map_err(|e| error_response(StatusCode::BAD_REQUEST, format!("Invalid JSON body: {e}")))?;
    match val {
        Value::Object(map) => Ok(map),
        _ => Err(error_response(
            StatusCode::BAD_REQUEST,
            "Request body must be a JSON object.",
        )),
    }
}

fn parse_chapter_index(raw: &str) -> AppResult<usize> {
    if raw.is_empty()
        || !raw.bytes().all(|b| b.is_ascii_digit())
        || (raw.len() > 1 && raw.starts_with('0'))
    {
        return Err(AppError::Validation("Invalid chapter index.".to_string()));
    }
    raw.parse::<usize>()
        .map_err(|_| AppError::Validation("Invalid chapter index.".to_string()))
}

fn chapter_locked_response(chapter_index: usize, locked_chapters: &[usize]) -> Response {
    json_response(
        StatusCode::CONFLICT,
        json!({
            "error": format!("第 {} 章已锁定，请先解锁后再修改。", chapter_index + 1),
            "code": "chapter_locked",
            "chapter_index": chapter_index,
            "locked_chapters": locked_chapters,
        }),
    )
}

fn check_version_conflict(
    existing: &Map<String, Value>,
    payload: &Map<String, Value>,
) -> AppResult<()> {
    let existing_chapters_len = existing
        .get("chapters")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter(|v| v.is_string()).count())
        .unwrap_or(0);
    let existing_updated_at = existing
        .get("_updated_at")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let mut version_conflict = false;
    if let Some(expected_ts) = payload.get("expected_updated_at").filter(|v| !v.is_null()) {
        let Some(expected_str) = expected_ts.as_str() else {
            return Err(AppError::Validation(
                "Field 'expected_updated_at' must be a string.".to_string(),
            ));
        };
        if expected_str != existing_updated_at {
            version_conflict = true;
        }
    }

    if let Some(expected_cnt) = payload
        .get("expected_chapter_count")
        .filter(|v| !v.is_null())
    {
        let expected_num = if expected_cnt.is_boolean() {
            None
        } else {
            expected_cnt.as_u64()
        };
        let Some(expected_num) = expected_num else {
            return Err(AppError::Validation(
                "Field 'expected_chapter_count' must be an integer.".to_string(),
            ));
        };
        if (existing_chapters_len as u64) != expected_num {
            version_conflict = true;
        }
    }

    if version_conflict {
        return Err(AppError::Conflict {
            message: "存档已被其他操作（如续写）更新，请先刷新最新存档再合并修改。".to_string(),
            code: "version_conflict".to_string(),
            current_updated_at: Some(existing_updated_at),
            current_chapter_count: Some(existing_chapters_len),
        });
    }
    Ok(())
}

fn parse_outline_fields(
    payload: &Map<String, Value>,
) -> Result<(Option<String>, Option<Vec<String>>), Response> {
    let plot_outline = match payload.get("plot_outline") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => {
            return Err(error_response(
                StatusCode::BAD_REQUEST,
                "Field 'plot_outline' must be a string.",
            ));
        }
    };
    let chapter_beats = match payload.get("chapter_beats") {
        None | Some(Value::Null) => None,
        Some(Value::Array(arr)) => {
            let mut beats = Vec::with_capacity(arr.len());
            for item in arr {
                let Some(s) = item.as_str() else {
                    return Err(error_response(
                        StatusCode::BAD_REQUEST,
                        "Field 'chapter_beats' must be a list of strings.",
                    ));
                };
                beats.push(s.to_string());
            }
            Some(beats)
        }
        Some(_) => {
            return Err(error_response(
                StatusCode::BAD_REQUEST,
                "Field 'chapter_beats' must be a list of strings.",
            ));
        }
    };
    Ok((plot_outline, chapter_beats))
}

fn get_story_chapters(story: &Map<String, Value>) -> Vec<String> {
    story
        .get("chapters")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .map(normalize_chapter_text)
                .collect()
        })
        .unwrap_or_default()
}

fn get_story_summaries(story: &Map<String, Value>, chapters: &[String]) -> Vec<String> {
    let raw: Vec<String> = story
        .get("chapter_summaries")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    ensure_chapter_summaries(chapters, &raw)
}

fn get_str_field<'a>(map: &'a Map<String, Value>, key: &str) -> &'a str {
    map.get(key).and_then(|v| v.as_str()).unwrap_or("")
}

pub async fn health() -> Response {
    json_response(StatusCode::OK, json!({ "status": "ok" }))
}

pub async fn serve_h5_index(State(state): State<Arc<AppState>>) -> Response {
    serve_h5_asset(&state, "index.html")
}

pub async fn serve_h5_path(
    State(state): State<Arc<AppState>>,
    AxumPath(path): AxumPath<String>,
) -> Response {
    let trimmed = path.trim_start_matches('/');
    let rel = if trimmed.is_empty() {
        "index.html"
    } else {
        trimmed
    };
    serve_h5_asset(&state, rel)
}

fn is_safe_relative_asset_path(relative: &str) -> bool {
    if relative.contains('\\') || relative.contains(':') || relative.contains('\0') {
        return false;
    }
    Path::new(relative)
        .components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

fn serve_h5_asset(state: &AppState, relative: &str) -> Response {
    if !is_safe_relative_asset_path(relative) {
        return (StatusCode::FORBIDDEN, "Forbidden").into_response();
    }

    // Prefer disk directory if explicitly configured and present (helpful for live H5 editing),
    // otherwise serve embedded H5 assets compiled into the binary.
    if let Some(ref dir) = state.h5_dir {
        if let (Ok(base_canon), Ok(target_canon)) =
            (fs::canonicalize(dir), fs::canonicalize(dir.join(relative)))
        {
            if !target_canon.starts_with(&base_canon) {
                return (StatusCode::FORBIDDEN, "Forbidden").into_response();
            }
            if target_canon.is_file() {
                if let Ok(bytes) = fs::read(&target_canon) {
                    return asset_response(relative, bytes);
                }
            }
        }
    }

    if let Some(file) = EmbeddedH5::get(relative) {
        return asset_response(relative, file.data.into_owned());
    }

    (StatusCode::NOT_FOUND, "File Not Found").into_response()
}

fn asset_response(path: &str, bytes: Vec<u8>) -> Response {
    let mime = mime_guess::from_path(Path::new(path))
        .first_or_octet_stream()
        .to_string();
    let content_type =
        if mime.starts_with("text/") || mime.contains("javascript") || mime.contains("json") {
            format!("{mime}; charset=utf-8")
        } else {
            mime
        };
    let mut headers = HeaderMap::new();
    if let Ok(val) = HeaderValue::from_str(&content_type) {
        headers.insert(header::CONTENT_TYPE, val);
    }
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    (StatusCode::OK, headers, bytes).into_response()
}

pub async fn get_stories(State(state): State<Arc<AppState>>) -> Response {
    let items = list_stories(&state.results_dir, &state.base_config.workflow_mode);
    json_response(StatusCode::OK, Value::Array(items))
}

pub async fn get_story(
    State(state): State<Arc<AppState>>,
    AxumPath(story_id): AxumPath<String>,
) -> Response {
    let (_, path) = match validated_story_path(&state.results_dir, &story_id) {
        Ok(v) => v,
        Err(e) => return app_error_response(e),
    };
    if !path.exists() {
        return error_response(StatusCode::NOT_FOUND, "Story not found");
    }
    match read_story_file(&path) {
        Ok(data) => json_response(StatusCode::OK, Value::Object(data)),
        Err(e) => app_error_response(e),
    }
}

pub async fn delete_story(
    State(state): State<Arc<AppState>>,
    AxumPath(story_id): AxumPath<String>,
) -> Response {
    let (safe_id, path) = match validated_story_path(&state.results_dir, &story_id) {
        Ok(v) => v,
        Err(e) => return app_error_response(e),
    };
    let _lease =
        match StoryWriteLease::try_acquire(Arc::clone(&state.task_registry), &safe_id, "delete") {
            Ok(l) => l,
            Err(_) => {
                return app_error_response(AppError::Conflict {
                    message: "该作品正在续写或保存中，请等待当前操作完成后再删除。".to_string(),
                    code: "story_locked".to_string(),
                    current_updated_at: None,
                    current_chapter_count: None,
                });
            }
        };
    if !path.exists() {
        return error_response(StatusCode::NOT_FOUND, "Story not found");
    }
    match fs::remove_file(&path) {
        Ok(_) => json_response(StatusCode::OK, json!({ "deleted": safe_id })),
        Err(e) => app_error_response(AppError::from(e)),
    }
}

pub async fn patch_story(
    State(state): State<Arc<AppState>>,
    AxumPath(story_id): AxumPath<String>,
    body: Bytes,
) -> Response {
    let (safe_id, path) = match validated_story_path(&state.results_dir, &story_id) {
        Ok(v) => v,
        Err(e) => return app_error_response(e),
    };
    let payload = match parse_json_object(&body) {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    if payload.contains_key("locked_chapters") || payload.contains_key("chapter_previous_versions")
    {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "请使用专用接口修改章节锁定状态或历史版本。",
                "code": "protected_field",
            }),
        );
    }

    let _lease =
        match StoryWriteLease::try_acquire(Arc::clone(&state.task_registry), &safe_id, "patch") {
            Ok(l) => l,
            Err(_) => {
                return app_error_response(AppError::Conflict {
                    message: "该作品正在续写或保存中，请等待当前操作完成后再保存修改。".to_string(),
                    code: "story_locked".to_string(),
                    current_updated_at: None,
                    current_chapter_count: None,
                });
            }
        };

    if !path.exists() {
        return error_response(StatusCode::NOT_FOUND, "Story not found");
    }

    let existing_story = match read_story_file(&path) {
        Ok(s) => s,
        Err(e) => return app_error_response(e),
    };

    let existing_chapters = get_story_chapters(&existing_story);
    let existing_updated_at = get_str_field(&existing_story, "_updated_at").to_string();

    if let Err(e) = check_version_conflict(&existing_story, &payload) {
        return app_error_response(e);
    }

    let existing_locked = normalize_locked_chapters(
        existing_story.get("locked_chapters"),
        existing_chapters.len(),
    );
    let existing_summaries = get_story_summaries(&existing_story, &existing_chapters);

    const ALLOWED_FIELDS: [&str; 12] = [
        "story_title",
        "story_brief",
        "story_bible",
        "character_sheets",
        "plot_outline",
        "current_chapter_draft",
        "chapters",
        "chapter_summaries",
        "continuity_notes",
        "showrunner_status",
        "final_manuscript",
        "target_chapter_length",
    ];
    let mut updates = Map::new();
    for key in ALLOWED_FIELDS {
        if let Some(val) = payload.get(key) {
            updates.insert(key.to_string(), val.clone());
        }
    }
    if updates.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "No updatable fields provided.");
    }

    for protected_key in [
        "story_brief",
        "story_bible",
        "character_sheets",
        "plot_outline",
        "continuity_notes",
    ] {
        let Some(incoming) = updates.get(protected_key) else {
            continue;
        };
        let incoming_empty = match incoming {
            Value::Null => true,
            Value::String(s) => s.trim().is_empty(),
            _ => {
                return error_response(
                    StatusCode::BAD_REQUEST,
                    format!("Field '{protected_key}' must be a string."),
                );
            }
        };
        let existing_nonempty = existing_story
            .get(protected_key)
            .and_then(|v| v.as_str())
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        if incoming_empty && existing_nonempty {
            updates.remove(protected_key);
        }
    }

    let chapters_updated = updates.contains_key("chapters");
    if let Some(raw_summaries_val) = updates.get("chapter_summaries") {
        let Some(arr) = raw_summaries_val.as_array() else {
            return error_response(
                StatusCode::BAD_REQUEST,
                "Field 'chapter_summaries' must be a list of strings.",
            );
        };
        let mut raw_summaries = Vec::with_capacity(arr.len());
        for item in arr {
            let Some(s) = item.as_str() else {
                return error_response(
                    StatusCode::BAD_REQUEST,
                    "Field 'chapter_summaries' must be a list of strings.",
                );
            };
            raw_summaries.push(s);
        }
        for &locked_idx in &existing_locked {
            if locked_idx >= raw_summaries.len() {
                if !chapters_updated {
                    return chapter_locked_response(locked_idx, &existing_locked);
                }
            } else if raw_summaries[locked_idx].trim() != existing_summaries[locked_idx].trim() {
                return chapter_locked_response(locked_idx, &existing_locked);
            }
        }
    }

    if !chapters_updated && !existing_locked.is_empty() {
        if let Some(raw_manuscript) = updates.get("final_manuscript") {
            let incoming = match raw_manuscript {
                Value::Null => "",
                Value::String(s) => s.as_str(),
                _ => {
                    return error_response(
                        StatusCode::BAD_REQUEST,
                        "Field 'final_manuscript' must be a string or null.",
                    );
                }
            };
            let normalized_incoming = incoming.replace("\r\n", "\n").trim().to_string();
            if normalized_incoming != render_manuscript(&existing_chapters) {
                return chapter_locked_response(existing_locked[0], &existing_locked);
            }
        }
        if let Some(raw_draft) = updates.get("current_chapter_draft") {
            let incoming = match raw_draft {
                Value::Null => "",
                Value::String(s) => s.as_str(),
                _ => {
                    return error_response(
                        StatusCode::BAD_REQUEST,
                        "Field 'current_chapter_draft' must be a string or null.",
                    );
                }
            };
            if let Some(last_idx) = existing_chapters.len().checked_sub(1) {
                if existing_locked.contains(&last_idx)
                    && normalize_chapter_text(incoming) != existing_chapters[last_idx]
                {
                    return chapter_locked_response(last_idx, &existing_locked);
                }
            }
        }
    }

    if let Some(raw_chapters_val) = updates.get("chapters").cloned() {
        let Some(arr) = raw_chapters_val.as_array() else {
            return error_response(
                StatusCode::BAD_REQUEST,
                "Field 'chapters' must be a list of strings.",
            );
        };
        let mut raw_strings = Vec::with_capacity(arr.len());
        for item in arr {
            let Some(s) = item.as_str() else {
                return error_response(
                    StatusCode::BAD_REQUEST,
                    "Field 'chapters' must be a list of strings.",
                );
            };
            raw_strings.push(s);
        }

        let normalized_chapters: Vec<String> = raw_strings
            .into_iter()
            .map(normalize_chapter_text)
            .collect();
        if normalized_chapters.is_empty() || normalized_chapters.iter().any(|c| c.is_empty()) {
            return error_response(
                StatusCode::BAD_REQUEST,
                "章节正文不能为空，无法通过局部编辑清空整章。",
            );
        }
        for &locked_idx in &existing_locked {
            if locked_idx >= normalized_chapters.len()
                || normalized_chapters[locked_idx] != existing_chapters[locked_idx]
            {
                return chapter_locked_response(locked_idx, &existing_locked);
            }
        }

        let mut next_previous_versions = normalize_chapter_previous_versions(
            existing_story.get("chapter_previous_versions"),
            normalized_chapters.len(),
        );
        let mut next_summaries = Vec::with_capacity(normalized_chapters.len());
        for (idx, chapter) in normalized_chapters.iter().enumerate() {
            if idx < existing_chapters.len() && chapter != &existing_chapters[idx] {
                next_previous_versions.insert(
                    idx.to_string(),
                    json!({
                        "text": existing_chapters[idx],
                        "summary": existing_summaries[idx],
                        "saved_at": existing_updated_at,
                        "source": "edit",
                    }),
                );
            }
            if idx < existing_chapters.len()
                && chapter == &existing_chapters[idx]
                && !existing_summaries[idx].is_empty()
            {
                next_summaries.push(existing_summaries[idx].clone());
            } else {
                next_summaries.push(summarize_chapter_fallback(chapter, 360));
            }
        }

        let final_manuscript = render_manuscript(&normalized_chapters);
        let current_draft = normalized_chapters.last().cloned().unwrap_or_default();
        updates.insert("chapters".to_string(), json!(normalized_chapters));
        updates.insert("chapter_summaries".to_string(), json!(next_summaries));
        updates.insert(
            "chapter_previous_versions".to_string(),
            Value::Object(next_previous_versions),
        );
        updates.insert("final_manuscript".to_string(), json!(final_manuscript));
        updates.insert("current_chapter_draft".to_string(), json!(current_draft));
    }

    let mut updated_story = existing_story.clone();
    for (k, v) in updates {
        updated_story.insert(k, v);
    }

    if !chapters_updated && payload.contains_key("chapter_summaries") {
        let chaps: Vec<String> = updated_story
            .get("chapters")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let sums: Vec<String> = updated_story
            .get("chapter_summaries")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        updated_story.insert(
            "chapter_summaries".to_string(),
            json!(ensure_chapter_summaries(&chaps, &sums)),
        );
    }

    let mut final_story = apply_story_metadata(
        &existing_story,
        &updated_story,
        None,
        None,
        &state.base_config.workflow_mode,
    );

    if let Err(e) = write_story_file(&path, &mut final_story, &state.task_registry) {
        return app_error_response(e);
    }

    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&safe_id)
        .to_string();
    final_story.insert("story_id".to_string(), json!(stem));
    json_response(StatusCode::OK, Value::Object(final_story))
}

pub async fn create_task(State(state): State<Arc<AppState>>, body: Bytes) -> Response {
    let mut payload = match parse_json_object(&body) {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    let prompt = payload
        .get("prompt")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .unwrap_or("");
    if prompt.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "Field 'prompt' is required.");
    }

    let (_, chapter_count, _) =
        match validate_workshop_request(&payload, state.base_config.target_chapters) {
            Ok(v) => v,
            Err(e) => return app_error_response(e),
        };
    payload.insert("chapters".to_string(), json!(chapter_count));

    let overrides = match build_request_overrides(&payload, state.base_config.target_chapters) {
        Ok(o) => o,
        Err(e) => return app_error_response(e),
    };
    payload.insert(
        "style_reference".to_string(),
        json!(overrides.style_reference.clone().unwrap_or_default()),
    );

    let task = state.task_registry.create(payload, Some(overrides));
    let snapshot = task.snapshot(0);

    let state_clone = Arc::clone(&state);
    let task_clone = Arc::clone(&task);
    tokio::spawn(async move {
        run_background_task(state_clone, task_clone).await;
    });

    json_response(StatusCode::ACCEPTED, snapshot)
}

struct TaskEventSink {
    task: Arc<StoryTask>,
    require_outline: bool,
}

#[async_trait]
impl EventSink for TaskEventSink {
    async fn on_event(&self, event: WorkflowEvent) -> bool {
        let is_outline = event
            .data
            .as_ref()
            .and_then(|d| d.get("node"))
            .and_then(|n| n.as_str())
            == Some("Outline Agent");
        self.task
            .append_event(&event, self.require_outline && is_outline);
        self.task.wait_if_paused().await;
        true
    }

    fn take_outline_override(&self) -> Option<OutlineOverride> {
        self.task.take_outline_override()
    }
}

async fn run_background_task(state: Arc<AppState>, task: Arc<StoryTask>) {
    let result: Result<(), AppError> = async {
        let payload = task.payload.clone();
        let overrides = match task.overrides.clone() {
            Some(o) => o,
            None => build_request_overrides(&payload, state.base_config.target_chapters)?,
        };
        let runner = state
            .factory
            .create_runner(&state.base_config, &overrides)?;
        let raw_prompt = payload
            .get("prompt")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let enriched_prompt = enrich_generation_prompt(raw_prompt, &payload);
        let chapters = payload
            .get("chapters")
            .and_then(|v| v.as_u64())
            .map(|n| n as usize)
            .unwrap_or(state.base_config.target_chapters);
        let require_outline = payload
            .get("confirm_outline")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        task.wait_if_paused().await;
        task.set_running();

        let sink = TaskEventSink {
            task: Arc::clone(&task),
            require_outline,
        };
        runner
            .generate_story_stream(&enriched_prompt, Some(chapters), &sink)
            .await?;

        let mut final_state = task.clone_last_state();
        let mut final_manuscript = final_state
            .get("final_manuscript")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .unwrap_or_default();

        if final_manuscript.is_empty() {
            if let Some(arr) = final_state.get("chapters").and_then(|v| v.as_array()) {
                let chaps: Vec<String> = arr
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect();
                if !chaps.is_empty() {
                    final_manuscript = render_manuscript(&chaps);
                    final_state.insert("final_manuscript".to_string(), json!(final_manuscript));
                }
            }
        }

        if final_manuscript.is_empty() {
            return Err(AppError::Workflow(
                "Story generation finished without a final manuscript.".to_string(),
            ));
        }

        task.set_saving(true);

        let response =
            build_story_response_payload(&final_state, &final_manuscript, Some(&overrides));
        let story_id = save_new_story(
            &state.results_dir,
            &payload,
            &response,
            &state.task_registry,
            &state.base_config.workflow_mode,
        )?;
        let workflow_mode = response
            .get("workflow_mode")
            .and_then(|v| v.as_str())
            .unwrap_or("quick");
        let chapter_len = response
            .get("chapters")
            .and_then(|v| v.as_array())
            .map(|a| a.len())
            .unwrap_or(0);

        task.mark_completed(story_id, workflow_mode, chapter_len);
        Ok(())
    }
    .await;

    if let Err(err) = result {
        task.mark_failed(err.to_string(), err.type_name());
    }
}

pub async fn get_task(
    State(state): State<Arc<AppState>>,
    AxumPath(task_id): AxumPath<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some(task) = state.task_registry.get(task_id.trim_matches('/')) else {
        return error_response(StatusCode::NOT_FOUND, "Task not found.");
    };
    let after = query
        .get("after")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    json_response(StatusCode::OK, task.snapshot(after))
}

pub async fn control_task_default(
    State(state): State<Arc<AppState>>,
    AxumPath(task_id): AxumPath<String>,
) -> Response {
    control_task_inner(&state, &task_id, "resume", &Bytes::new())
}

pub async fn control_task_action(
    State(state): State<Arc<AppState>>,
    AxumPath((task_id, action)): AxumPath<(String, String)>,
    body: Bytes,
) -> Response {
    control_task_inner(&state, &task_id, &action, &body)
}

fn control_task_inner(state: &AppState, task_id: &str, action: &str, body: &Bytes) -> Response {
    let Some(task) = state.task_registry.get(task_id.trim_matches('/')) else {
        return error_response(StatusCode::NOT_FOUND, "Task not found.");
    };
    match action {
        "pause" => task.pause(),
        "outline" => {
            if body.iter().all(|b| b.is_ascii_whitespace()) {
                return error_response(
                    StatusCode::BAD_REQUEST,
                    "Request body must be a JSON object.",
                );
            }
            let payload = match parse_json_object(body) {
                Ok(p) => p,
                Err(resp) => return resp,
            };
            let (plot_outline, chapter_beats) = match parse_outline_fields(&payload) {
                Ok(v) => v,
                Err(resp) => return resp,
            };
            if let Err(e) = task.update_outline(plot_outline, chapter_beats) {
                return app_error_response(e);
            }
        }
        "approve-outline" => {
            let payload = if body.iter().all(|b| b.is_ascii_whitespace()) {
                Map::new()
            } else {
                match parse_json_object(body) {
                    Ok(p) => p,
                    Err(resp) => return resp,
                }
            };
            let (plot_outline, chapter_beats) = match parse_outline_fields(&payload) {
                Ok(v) => v,
                Err(resp) => return resp,
            };
            let override_opt = if plot_outline.is_some() || chapter_beats.is_some() {
                Some(OutlineOverride {
                    plot_outline,
                    chapter_beats,
                })
            } else {
                None
            };
            if let Err(e) = task.approve_outline(override_opt) {
                return app_error_response(e);
            }
        }
        "resume" => task.resume(),
        _ => return error_response(StatusCode::BAD_REQUEST, "Unsupported task action."),
    }
    json_response(StatusCode::OK, task.snapshot(0))
}

pub async fn handle_draft(State(state): State<Arc<AppState>>, body: Bytes) -> Response {
    let mut payload = match parse_json_object(&body) {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    let prompt = payload
        .get("prompt")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .unwrap_or("")
        .to_string();
    if prompt.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "Field 'prompt' is required.");
    }

    let (_, chapter_count, _) =
        match validate_workshop_request(&payload, state.base_config.target_chapters) {
            Ok(v) => v,
            Err(e) => return app_error_response(e),
        };
    let overrides = match build_request_overrides(&payload, state.base_config.target_chapters) {
        Ok(o) => o,
        Err(e) => return app_error_response(e),
    };
    payload.insert(
        "style_reference".to_string(),
        json!(overrides.style_reference.clone().unwrap_or_default()),
    );

    let runner = match state.factory.create_runner(&state.base_config, &overrides) {
        Ok(r) => r,
        Err(e) => return app_error_response(e),
    };
    let generation_prompt = enrich_generation_prompt(&prompt, &payload);
    let (story_state, manuscript) = match runner
        .generate_story(&generation_prompt, Some(chapter_count))
        .await
    {
        Ok(r) => r,
        Err(e) => return app_error_response(e),
    };

    let state_map = serde_json::to_value(&story_state)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let mut response = build_story_response_payload(&state_map, &manuscript, Some(&overrides));
    let story_id = match save_new_story(
        &state.results_dir,
        &payload,
        &response,
        &state.task_registry,
        &state.base_config.workflow_mode,
    ) {
        Ok(id) => id,
        Err(e) => return app_error_response(e),
    };
    response.insert("story_id".to_string(), json!(story_id));
    json_response(StatusCode::OK, Value::Object(response))
}

fn merge_state_event(last_state: &mut Map<String, Value>, event: &WorkflowEvent) {
    if event.event == "node_complete" {
        if let Some(obj) = event.data.as_ref().and_then(|v| v.as_object()) {
            for (k, v) in obj {
                last_state.insert(k.clone(), v.clone());
            }
        }
    } else if event.event == "story_complete" {
        if let Some(obj) = event.data.as_ref().and_then(|v| v.as_object()) {
            for (k, v) in obj {
                let is_empty = match v {
                    Value::Null => true,
                    Value::String(s) => s.is_empty(),
                    Value::Array(a) => a.is_empty(),
                    _ => false,
                };
                if !is_empty || !last_state.contains_key(k) {
                    last_state.insert(k.clone(), v.clone());
                }
            }
        }
    }
}

fn completed_manuscript_if_valid(
    last_state: &Map<String, Value>,
    expected_chapters: usize,
) -> Option<String> {
    let showrunner_status = last_state
        .get("showrunner_status")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if showrunner_status != "Complete" {
        return None;
    }
    let chapters: Vec<String> = last_state
        .get("chapters")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .map(normalize_chapter_text)
                .collect()
        })
        .unwrap_or_default();
    if chapters.len() != expected_chapters || chapters.iter().any(|c| c.is_empty()) {
        return None;
    }
    let manuscript = last_state
        .get("final_manuscript")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| render_manuscript(&chapters));
    if manuscript.trim().is_empty() {
        return None;
    }
    Some(manuscript)
}

struct SseDraftSink {
    tx: mpsc::Sender<Result<SseEvent, Infallible>>,
    last_state: Mutex<Map<String, Value>>,
    saw_story_complete: AtomicBool,
}

#[async_trait]
impl EventSink for SseDraftSink {
    async fn on_event(&self, event: WorkflowEvent) -> bool {
        let Ok(json_str) = serde_json::to_string(&event) else {
            return true;
        };
        // Send BEFORE updating last_state so a disconnected client never leaves partial state to save.
        if self
            .tx
            .send(Ok(SseEvent::default().data(json_str)))
            .await
            .is_err()
        {
            return false;
        }
        if event.event == "node_complete" || event.event == "story_complete" {
            let mut guard = self.last_state.lock().await;
            merge_state_event(&mut guard, &event);
            if event.event == "story_complete" {
                self.saw_story_complete.store(true, Ordering::SeqCst);
            }
        }
        true
    }
}

pub async fn handle_draft_stream(State(state): State<Arc<AppState>>, body: Bytes) -> Response {
    let mut payload = match parse_json_object(&body) {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    let prompt = payload
        .get("prompt")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .unwrap_or("")
        .to_string();
    if prompt.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "Field 'prompt' is required.");
    }

    let (_, chapter_count, _) =
        match validate_workshop_request(&payload, state.base_config.target_chapters) {
            Ok(v) => v,
            Err(e) => return app_error_response(e),
        };
    let overrides = match build_request_overrides(&payload, state.base_config.target_chapters) {
        Ok(o) => o,
        Err(e) => return app_error_response(e),
    };
    payload.insert(
        "style_reference".to_string(),
        json!(overrides.style_reference.clone().unwrap_or_default()),
    );

    let (tx, rx) = mpsc::channel::<Result<SseEvent, Infallible>>(32);
    let state_clone = Arc::clone(&state);

    tokio::spawn(async move {
        let sink = SseDraftSink {
            tx: tx.clone(),
            last_state: Mutex::new(Map::new()),
            saw_story_complete: AtomicBool::new(false),
        };

        let run_res: Result<(), AppError> = async {
            let runner = state_clone
                .factory
                .create_runner(&state_clone.base_config, &overrides)?;
            let generation_prompt = enrich_generation_prompt(&prompt, &payload);
            match runner
                .generate_story_stream(&generation_prompt, Some(chapter_count), &sink)
                .await
            {
                Ok(_) => {}
                Err(AppError::Cancelled) => return Ok(()),
                Err(err) => return Err(err),
            }

            if !sink.saw_story_complete.load(Ordering::SeqCst) {
                return Ok(());
            }
            let last_state = sink.last_state.lock().await.clone();
            let Some(manuscript) = completed_manuscript_if_valid(&last_state, chapter_count) else {
                return Ok(());
            };
            let response = build_story_response_payload(&last_state, &manuscript, Some(&overrides));
            let story_id = save_new_story(
                &state_clone.results_dir,
                &payload,
                &response,
                &state_clone.task_registry,
                &state_clone.base_config.workflow_mode,
            )?;
            let mode = response
                .get("workflow_mode")
                .and_then(|v| v.as_str())
                .unwrap_or("quick");
            let chaps = response
                .get("chapters")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            let saved = WorkflowEvent::story_saved(&story_id, mode, chaps, None);
            if let Ok(s) = serde_json::to_string(&saved) {
                let _ = tx.send(Ok(SseEvent::default().data(s))).await;
            }
            Ok(())
        }
        .await;

        if let Err(err) = run_res {
            let ev = WorkflowEvent::error_event(&err);
            if let Ok(s) = serde_json::to_string(&ev) {
                let _ = tx.send(Ok(SseEvent::default().data(s))).await;
            }
        }
    });

    sse_response(ReceiverStream::new(rx))
}

pub async fn handle_preview(State(state): State<Arc<AppState>>, body: Bytes) -> Response {
    let mut payload = match parse_json_object(&body) {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    let prompt = payload
        .get("prompt")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .unwrap_or("")
        .to_string();
    if prompt.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "Field 'prompt' is required.");
    }

    let (mode, _, _) = match validate_workshop_request(&payload, state.base_config.target_chapters)
    {
        Ok(v) => v,
        Err(e) => return app_error_response(e),
    };
    let overrides = match build_request_overrides(&payload, state.base_config.target_chapters) {
        Ok(o) => o,
        Err(e) => return app_error_response(e),
    };
    payload.insert(
        "style_reference".to_string(),
        json!(overrides.style_reference.clone().unwrap_or_default()),
    );

    let model = match state
        .factory
        .create_quick_model(&state.base_config, &overrides)
    {
        Ok(m) => m,
        Err(e) => return app_error_response(e),
    };

    let mut preview_prompt = enrich_generation_prompt(&prompt, &payload);
    preview_prompt.push_str(
        "\n\nWrite one self-contained Chinese fiction preview of about 200 Chinese characters. \
         Begin directly with prose. Do not add a title, outline, commentary, or Markdown.",
    );

    let system_prompt =
        "You write compact original fiction previews. Follow the supplied constraints, \
                         but never explain them or mention the reference author.";

    match model.generate(system_prompt, &preview_prompt).await {
        Ok(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return app_error_response(AppError::Workflow(
                    "Preview generation returned no text.".to_string(),
                ));
            }
            let truncated = take_first_chars(trimmed, 260);
            json_response(
                StatusCode::OK,
                json!({ "preview": truncated, "mode": mode }),
            )
        }
        Err(e) => app_error_response(e),
    }
}

pub async fn handle_edit(State(state): State<Arc<AppState>>, body: Bytes) -> Response {
    let payload = match parse_json_object(&body) {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    let text = payload
        .get("text")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .unwrap_or("");
    let action = payload
        .get("action")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("rewrite");
    let context = payload
        .get("context")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .unwrap_or("");
    let instruction = payload
        .get("instruction")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .unwrap_or("");

    if text.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "Field 'text' is required.");
    }
    if !VALID_EDIT_ACTIONS.contains(&action) {
        return error_response(
            StatusCode::BAD_REQUEST,
            format!(
                "Invalid action. Must be one of: {}",
                VALID_EDIT_ACTIONS.join(", ")
            ),
        );
    }

    match payload.get("story_id") {
        None | Some(Value::Null) => {}
        Some(Value::String(raw_story_id)) => {
            if !raw_story_id.is_empty() && raw_story_id.trim().is_empty() {
                return error_response(StatusCode::BAD_REQUEST, "Invalid story ID.");
            }
            if !raw_story_id.trim().is_empty() {
                let (_, story_path) = match validated_story_path(&state.results_dir, raw_story_id) {
                    Ok(v) => v,
                    Err(e) => return app_error_response(e),
                };
                if !story_path.exists() {
                    return error_response(StatusCode::NOT_FOUND, "Story not found.");
                }
                let raw_idx = match payload.get("chapter_index") {
                    Some(v) if !v.is_boolean() => v.as_i64(),
                    _ => None,
                };
                let Some(raw_idx) = raw_idx else {
                    return error_response(
                        StatusCode::BAD_REQUEST,
                        "Field 'chapter_index' must be an integer.",
                    );
                };
                let existing_story = match read_story_file(&story_path) {
                    Ok(s) => s,
                    Err(e) => return app_error_response(e),
                };
                let existing_chapters = get_story_chapters(&existing_story);
                if raw_idx < 0 || (raw_idx as usize) >= existing_chapters.len() {
                    return error_response(StatusCode::BAD_REQUEST, "Chapter index out of range.");
                }
                let chapter_index = raw_idx as usize;
                let locked_chapters = normalize_locked_chapters(
                    existing_story.get("locked_chapters"),
                    existing_chapters.len(),
                );
                if locked_chapters.contains(&chapter_index) {
                    return chapter_locked_response(chapter_index, &locked_chapters);
                }
            }
        }
        Some(_) => {
            return error_response(StatusCode::BAD_REQUEST, "Invalid story ID.");
        }
    }

    let overrides = RequestOverrides {
        llm_provider: payload
            .get("provider")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string()),
        quick_think_llm: payload
            .get("quick_model")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string()),
        ..Default::default()
    };

    let model = match state
        .factory
        .create_quick_model(&state.base_config, &overrides)
    {
        Ok(m) => m,
        Err(e) => return app_error_response(e),
    };

    let editor = StoryEditor::new(model);
    match editor.edit(text, action, context, instruction).await {
        Ok(res) => json_response(
            StatusCode::OK,
            json!({
                "edited_text": res.edited_text,
                "changes_summary": res.changes_summary,
            }),
        ),
        Err(e) => app_error_response(e),
    }
}

struct SseContinueSink {
    tx: mpsc::Sender<Result<SseEvent, Infallible>>,
    last_state: Mutex<Map<String, Value>>,
    saw_story_complete: AtomicBool,
    safe_id: String,
    existing_chapters: Vec<String>,
    existing_summaries: Vec<String>,
}

#[async_trait]
impl EventSink for SseContinueSink {
    async fn on_event(&self, event: WorkflowEvent) -> bool {
        let mut outbound = event.clone();
        if outbound.event == "node_complete" {
            if let Some(obj) = event.data.as_ref().and_then(|v| v.as_object()) {
                let mut merged = obj.clone();
                merged.insert("story_id".to_string(), json!(self.safe_id));

                let new_chapters: Vec<String> = obj
                    .get("chapters")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str())
                            .map(normalize_chapter_text)
                            .collect()
                    })
                    .unwrap_or_default();
                let new_summaries_raw: Vec<String> = obj
                    .get("chapter_summaries")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                let new_summaries = ensure_chapter_summaries(&new_chapters, &new_summaries_raw);

                let mut combined_chapters = self.existing_chapters.clone();
                combined_chapters.extend(new_chapters);
                let mut combined_summaries = self.existing_summaries.clone();
                combined_summaries.extend(new_summaries);

                let has_manuscript = merged
                    .get("final_manuscript")
                    .and_then(|v| v.as_str())
                    .map(|s| !s.is_empty())
                    .unwrap_or(false);
                if has_manuscript {
                    merged.insert(
                        "final_manuscript".to_string(),
                        json!(render_manuscript(&combined_chapters)),
                    );
                }
                merged.insert("chapters".to_string(), json!(combined_chapters));
                merged.insert("chapter_summaries".to_string(), json!(combined_summaries));
                outbound.data = Some(Value::Object(merged));
            }
        }
        let Ok(json_str) = serde_json::to_string(&outbound) else {
            return true;
        };
        // Send BEFORE updating last_state so a disconnected client never saves a partial continuation.
        if self
            .tx
            .send(Ok(SseEvent::default().data(json_str)))
            .await
            .is_err()
        {
            return false;
        }
        if event.event == "node_complete" || event.event == "story_complete" {
            let mut guard = self.last_state.lock().await;
            merge_state_event(&mut guard, &event);
            if event.event == "story_complete" {
                self.saw_story_complete.store(true, Ordering::SeqCst);
            }
        }
        true
    }
}

pub async fn handle_continue(State(state): State<Arc<AppState>>, body: Bytes) -> Response {
    let mut payload = match parse_json_object(&body) {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    let story_id = payload
        .get("story_id")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if story_id.trim().is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "Field 'story_id' is required.");
    }

    let (safe_id, path) = match validated_story_path(&state.results_dir, story_id) {
        Ok(v) => v,
        Err(e) => return app_error_response(e),
    };
    let lease = match StoryWriteLease::try_acquire(
        Arc::clone(&state.task_registry),
        &safe_id,
        "continue",
    ) {
        Ok(l) => l,
        Err(_) => {
            return app_error_response(AppError::Conflict {
                message: "该作品正在写入或续写中，请稍后再试。".to_string(),
                code: "story_locked".to_string(),
                current_updated_at: None,
                current_chapter_count: None,
            });
        }
    };

    if !path.exists() {
        return error_response(StatusCode::NOT_FOUND, "Story not found.");
    }

    let existing_story = match read_story_file(&path) {
        Ok(s) => s,
        Err(e) => return app_error_response(e),
    };

    // Always enforce continuation limits and persisted mode against stored `_workflow_mode`
    // so callers cannot bypass quick/standard limits or inherit wrong defaults via null/empty/override.
    let stored_mode = existing_story
        .get("_workflow_mode")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(normalize_workflow_mode)
        .unwrap_or_else(|| normalize_workflow_mode(&state.base_config.workflow_mode));
    payload.insert("mode".to_string(), json!(stored_mode));
    payload.remove("workflow_mode");

    let has_chapter_len = payload
        .get("chapter_length")
        .or_else(|| payload.get("target_chapter_length"))
        .map(|v| !v.is_null() && v.as_str().map(|s| !s.trim().is_empty()).unwrap_or(true))
        .unwrap_or(false);
    if !has_chapter_len {
        if let Some(len) = existing_story
            .get("_target_chapter_length")
            .filter(|v| !v.is_null())
            .or_else(|| {
                existing_story
                    .get("target_chapter_length")
                    .filter(|v| !v.is_null())
            })
        {
            payload.insert("chapter_length".to_string(), len.clone());
        }
    }
    let has_author_style = payload
        .get("author_style")
        .map(|v| !v.is_null())
        .unwrap_or(false);
    if !has_author_style {
        let style = existing_story
            .get("_author_style")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        payload.insert("author_style".to_string(), json!(style));
    }

    let inherited_style_reference = existing_story
        .get("_style_reference")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            existing_story
                .get("style_reference")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or("")
        .to_string();

    let existing_chapters: Vec<String> = existing_story
        .get("chapters")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let existing_summaries_raw: Vec<String> = existing_story
        .get("chapter_summaries")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let existing_summaries = ensure_chapter_summaries(&existing_chapters, &existing_summaries_raw);

    let used_continuations = existing_story
        .get("_continuation_count")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;

    let (continuation_mode, continue_chapters) =
        match validate_continuation_request(&payload, used_continuations) {
            Ok(v) => v,
            Err(e) => return app_error_response(e),
        };
    payload.insert("mode".to_string(), json!(continuation_mode));

    let mut overrides = match build_request_overrides(&payload, state.base_config.target_chapters) {
        Ok(o) => o,
        Err(e) => return app_error_response(e),
    };
    if overrides
        .style_reference
        .as_deref()
        .map(|s| s.is_empty())
        .unwrap_or(true)
        && !inherited_style_reference.is_empty()
    {
        overrides.style_reference = Some(inherited_style_reference);
    }
    payload.insert(
        "style_reference".to_string(),
        json!(overrides.style_reference.clone().unwrap_or_default()),
    );

    let get_existing_str = |k: &str| {
        existing_story
            .get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };

    overrides.continuation_context = Some(ContinuationContext {
        chapters: existing_chapters.clone(),
        chapter_summaries: existing_summaries.clone(),
        prior_chapter_count: existing_chapters.len(),
        prior_chapter_summaries: existing_summaries.clone(),
        prior_closing_excerpt: String::new(),
        story_title: get_existing_str("story_title"),
        story_bible: get_existing_str("story_bible"),
        character_sheets: get_existing_str("character_sheets"),
        continuity_notes: get_existing_str("continuity_notes"),
        style_reference: overrides.style_reference.clone().unwrap_or_default(),
    });

    let context_prompt = build_continuation_context_prompt(&existing_story, continue_chapters);
    let generation_prompt = enrich_generation_prompt(&context_prompt, &payload);

    let runner = match state.factory.create_runner(&state.base_config, &overrides) {
        Ok(r) => r,
        Err(e) => return app_error_response(e),
    };

    let (tx, rx) = mpsc::channel::<Result<SseEvent, Infallible>>(32);
    let state_clone = Arc::clone(&state);

    tokio::spawn(async move {
        // Hold the write lease for the full duration of the continuation stream.
        let _lease = lease;
        let sink = SseContinueSink {
            tx: tx.clone(),
            last_state: Mutex::new(Map::new()),
            saw_story_complete: AtomicBool::new(false),
            safe_id: safe_id.clone(),
            existing_chapters,
            existing_summaries,
        };

        let run_res: Result<(), AppError> = async {
            match runner
                .generate_story_stream(&generation_prompt, Some(continue_chapters), &sink)
                .await
            {
                Ok(_) => {}
                Err(AppError::Cancelled) => return Ok(()),
                Err(err) => return Err(err),
            }

            if !sink.saw_story_complete.load(Ordering::SeqCst) {
                return Ok(());
            }
            let last_state = sink.last_state.lock().await.clone();
            let Some(manuscript) = completed_manuscript_if_valid(&last_state, continue_chapters)
            else {
                return Ok(());
            };
            let generated_story =
                build_story_response_payload(&last_state, &manuscript, Some(&overrides));
            let merged_story = merge_story_payloads(&existing_story, &generated_story);
            let mut updated_story = apply_story_metadata(
                &existing_story,
                &merged_story,
                Some(&payload),
                None,
                &state_clone.base_config.workflow_mode,
            );
            updated_story.insert(
                "_continuation_count".to_string(),
                json!(used_continuations + 1),
            );
            write_story_file(&path, &mut updated_story, &state_clone.task_registry)?;

            let mode = generated_story
                .get("workflow_mode")
                .and_then(|v| v.as_str())
                .unwrap_or("quick");
            let total_chaps = merged_story
                .get("chapters")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            let updated_at = updated_story.get("_updated_at").and_then(|v| v.as_str());
            let saved = WorkflowEvent::story_saved(&safe_id, mode, total_chaps, updated_at);
            if let Ok(s) = serde_json::to_string(&saved) {
                let _ = tx.send(Ok(SseEvent::default().data(s))).await;
            }
            Ok(())
        }
        .await;

        if let Err(err) = run_res {
            let ev = WorkflowEvent::error_event(&err);
            if let Ok(s) = serde_json::to_string(&ev) {
                let _ = tx.send(Ok(SseEvent::default().data(s))).await;
            }
        }
    });

    sse_response(ReceiverStream::new(rx))
}

pub async fn handle_chapter_lock(
    State(state): State<Arc<AppState>>,
    AxumPath((story_id, raw_index)): AxumPath<(String, String)>,
    body: Bytes,
) -> Response {
    let (safe_id, path) = match validated_story_path(&state.results_dir, &story_id) {
        Ok(v) => v,
        Err(e) => return app_error_response(e),
    };
    let chapter_index = match parse_chapter_index(&raw_index) {
        Ok(i) => i,
        Err(e) => return app_error_response(e),
    };
    let payload = match parse_json_object(&body) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    let Some(locked_flag) = payload.get("locked").and_then(|v| v.as_bool()) else {
        return error_response(StatusCode::BAD_REQUEST, "Field 'locked' must be a boolean.");
    };

    let _lease =
        match StoryWriteLease::try_acquire(Arc::clone(&state.task_registry), &safe_id, "lock") {
            Ok(l) => l,
            Err(_) => {
                return app_error_response(AppError::Conflict {
                    message: "该作品正在续写或保存中，请等待当前操作完成后再修改锁定状态。"
                        .to_string(),
                    code: "story_locked".to_string(),
                    current_updated_at: None,
                    current_chapter_count: None,
                });
            }
        };

    if !path.exists() {
        return error_response(StatusCode::NOT_FOUND, "Story not found");
    }
    let existing_story = match read_story_file(&path) {
        Ok(s) => s,
        Err(e) => return app_error_response(e),
    };
    let existing_chapters = get_story_chapters(&existing_story);
    if chapter_index >= existing_chapters.len() {
        return error_response(StatusCode::BAD_REQUEST, "Chapter index out of range.");
    }
    if let Err(e) = check_version_conflict(&existing_story, &payload) {
        return app_error_response(e);
    }

    let mut locked_set: BTreeSet<usize> = normalize_locked_chapters(
        existing_story.get("locked_chapters"),
        existing_chapters.len(),
    )
    .into_iter()
    .collect();
    if locked_flag {
        locked_set.insert(chapter_index);
    } else {
        locked_set.remove(&chapter_index);
    }
    let next_locked: Vec<usize> = locked_set.into_iter().collect();

    let mut updated_story = existing_story.clone();
    updated_story.insert("locked_chapters".to_string(), json!(next_locked));
    let mut final_story = apply_story_metadata(
        &existing_story,
        &updated_story,
        None,
        None,
        &state.base_config.workflow_mode,
    );
    if let Err(e) = write_story_file(&path, &mut final_story, &state.task_registry) {
        return app_error_response(e);
    }

    json_response(
        StatusCode::OK,
        json!({
            "id": safe_id,
            "chapter_index": chapter_index,
            "locked": locked_flag,
            "locked_chapters": next_locked,
            "_updated_at": get_str_field(&final_story, "_updated_at"),
            "chapter_count": existing_chapters.len(),
        }),
    )
}

pub async fn handle_chapter_rewrite(
    State(state): State<Arc<AppState>>,
    AxumPath((story_id, raw_index)): AxumPath<(String, String)>,
    body: Bytes,
) -> Response {
    let (safe_id, path) = match validated_story_path(&state.results_dir, &story_id) {
        Ok(v) => v,
        Err(e) => return app_error_response(e),
    };
    let chapter_index = match parse_chapter_index(&raw_index) {
        Ok(i) => i,
        Err(e) => return app_error_response(e),
    };
    let payload = match parse_json_object(&body) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    let Some(instruction) = payload
        .get("instruction")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return error_response(StatusCode::BAD_REQUEST, "Field 'instruction' is required.");
    };

    if !path.exists() {
        return error_response(StatusCode::NOT_FOUND, "Story not found");
    }
    let existing_story = match read_story_file(&path) {
        Ok(s) => s,
        Err(e) => return app_error_response(e),
    };
    let chapters = get_story_chapters(&existing_story);
    if chapter_index >= chapters.len() {
        return error_response(StatusCode::BAD_REQUEST, "Chapter index out of range.");
    }
    let locked_chapters =
        normalize_locked_chapters(existing_story.get("locked_chapters"), chapters.len());
    if locked_chapters.contains(&chapter_index) {
        return chapter_locked_response(chapter_index, &locked_chapters);
    }
    if let Err(e) = check_version_conflict(&existing_story, &payload) {
        return app_error_response(e);
    }

    let chapter_summaries = get_story_summaries(&existing_story, &chapters);
    let chapter_beats = normalize_chapter_beats(existing_story.get("chapter_beats"), true);
    let current_beat = chapter_beats
        .get(chapter_index)
        .map(String::as_str)
        .unwrap_or("");
    let prev_normalized = if chapter_index > 0 {
        normalize_chapter_text(&chapters[chapter_index - 1])
    } else {
        String::new()
    };
    let previous_chapter_ending = if chapter_index > 0 {
        take_last_chars(&prev_normalized, 500)
    } else {
        ""
    };
    let style_reference = {
        let s = get_str_field(&existing_story, "_style_reference");
        if !s.is_empty() {
            s
        } else {
            get_str_field(&existing_story, "style_reference")
        }
    };
    let target_len_val = existing_story
        .get("_target_chapter_length")
        .filter(|v| !v.is_null() && v.as_str().map(|s| !s.trim().is_empty()).unwrap_or(true))
        .or_else(|| {
            existing_story.get("target_chapter_length").filter(|v| {
                !v.is_null() && v.as_str().map(|s| !s.trim().is_empty()).unwrap_or(true)
            })
        });
    let target_chapter_length =
        normalize_target_chapter_length_value(target_len_val, DEFAULT_TARGET_CHAPTER_LENGTH);
    let author_style_key = {
        let s = get_str_field(&existing_story, "_author_style");
        if !s.is_empty() {
            s
        } else {
            get_str_field(&existing_story, "author_style")
        }
    };
    let author_style_guidance = get_author_style_guidance(author_style_key);
    let output_language = if state.base_config.output_language.trim().is_empty() {
        "Chinese"
    } else {
        state.base_config.output_language.as_str()
    };

    let model = match state
        .factory
        .create_quick_model(&state.base_config, &RequestOverrides::default())
    {
        Ok(m) => m,
        Err(e) => return app_error_response(e),
    };

    let rewriter = ChapterRewriter::new(model);
    let params = ChapterRewriteParams {
        chapter_index: chapter_index + 1,
        total_chapters: chapters.len(),
        original_chapter: &chapters[chapter_index],
        instruction,
        story_brief: get_str_field(&existing_story, "story_brief"),
        story_bible: get_str_field(&existing_story, "story_bible"),
        character_sheets: get_str_field(&existing_story, "character_sheets"),
        plot_outline: get_str_field(&existing_story, "plot_outline"),
        current_beat,
        prior_summaries: &chapter_summaries[..chapter_index],
        previous_chapter_ending,
        style_reference,
        continuity_notes: get_str_field(&existing_story, "continuity_notes"),
        target_chapter_length,
        output_language,
        author_style_guidance: &author_style_guidance,
    };

    let result = match rewriter.rewrite(&params).await {
        Ok(r) => r,
        Err(e) => return app_error_response(e),
    };

    let rewritten_text = normalize_chapter_text(&result.rewritten_text);
    if rewritten_text.is_empty() {
        return app_error_response(AppError::Workflow(
            "Chapter rewriter returned empty text.".to_string(),
        ));
    }
    let changes_summary = result.changes_summary.trim().to_string();
    let chapter_summary = {
        let s = result.chapter_summary.trim();
        if !s.is_empty() {
            s.to_string()
        } else {
            summarize_chapter_fallback(&rewritten_text, 360)
        }
    };

    json_response(
        StatusCode::OK,
        json!({
            "id": safe_id,
            "chapter_index": chapter_index,
            "original_text": chapters[chapter_index],
            "rewritten_text": rewritten_text,
            "changes_summary": changes_summary,
            "chapter_summary": chapter_summary,
            "base_updated_at": get_str_field(&existing_story, "_updated_at"),
            "base_chapter_count": chapters.len(),
            "affects_later_chapters": chapter_index + 1 < chapters.len(),
            "later_chapter_count": chapters.len().saturating_sub(chapter_index + 1),
        }),
    )
}

pub async fn handle_chapter_rewrite_accept(
    State(state): State<Arc<AppState>>,
    AxumPath((story_id, raw_index)): AxumPath<(String, String)>,
    body: Bytes,
) -> Response {
    let (safe_id, path) = match validated_story_path(&state.results_dir, &story_id) {
        Ok(v) => v,
        Err(e) => return app_error_response(e),
    };
    let chapter_index = match parse_chapter_index(&raw_index) {
        Ok(i) => i,
        Err(e) => return app_error_response(e),
    };
    let payload = match parse_json_object(&body) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    let Some(raw_rewritten) = payload.get("rewritten_text").and_then(|v| v.as_str()) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "Field 'rewritten_text' is required.",
        );
    };
    let normalized_rewritten = normalize_chapter_text(raw_rewritten);
    if normalized_rewritten.is_empty() {
        return error_response(
            StatusCode::BAD_REQUEST,
            "Field 'rewritten_text' is required.",
        );
    }
    let summary_override = match payload.get("chapter_summary") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.trim().to_string()),
        Some(_) => {
            return error_response(
                StatusCode::BAD_REQUEST,
                "Field 'chapter_summary' must be a string.",
            );
        }
    };

    let _lease = match StoryWriteLease::try_acquire(
        Arc::clone(&state.task_registry),
        &safe_id,
        "rewrite_accept",
    ) {
        Ok(l) => l,
        Err(_) => {
            return app_error_response(AppError::Conflict {
                message: "该作品正在续写或保存中，请等待当前操作完成后再应用重写。".to_string(),
                code: "story_locked".to_string(),
                current_updated_at: None,
                current_chapter_count: None,
            });
        }
    };

    if !path.exists() {
        return error_response(StatusCode::NOT_FOUND, "Story not found");
    }
    let existing_story = match read_story_file(&path) {
        Ok(s) => s,
        Err(e) => return app_error_response(e),
    };
    let existing_chapters = get_story_chapters(&existing_story);
    if chapter_index >= existing_chapters.len() {
        return error_response(StatusCode::BAD_REQUEST, "Chapter index out of range.");
    }
    let locked_chapters = normalize_locked_chapters(
        existing_story.get("locked_chapters"),
        existing_chapters.len(),
    );
    if locked_chapters.contains(&chapter_index) {
        return chapter_locked_response(chapter_index, &locked_chapters);
    }
    if let Err(e) = check_version_conflict(&existing_story, &payload) {
        return app_error_response(e);
    }

    let existing_summaries = get_story_summaries(&existing_story, &existing_chapters);
    let existing_updated_at = get_str_field(&existing_story, "_updated_at").to_string();
    let mut previous_versions = normalize_chapter_previous_versions(
        existing_story.get("chapter_previous_versions"),
        existing_chapters.len(),
    );
    if normalized_rewritten != existing_chapters[chapter_index] {
        previous_versions.insert(
            chapter_index.to_string(),
            json!({
                "text": existing_chapters[chapter_index],
                "summary": existing_summaries[chapter_index],
                "saved_at": existing_updated_at,
                "source": "rewrite",
            }),
        );
    }

    let mut next_chapters = existing_chapters;
    next_chapters[chapter_index] = normalized_rewritten.clone();
    let mut next_summaries = existing_summaries;
    next_summaries[chapter_index] = summary_override
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| summarize_chapter_fallback(&normalized_rewritten, 360));
    let affects_later = chapter_index + 1 < next_chapters.len();
    let current_draft = next_chapters.last().cloned().unwrap_or_default();
    let final_manuscript = render_manuscript(&next_chapters);

    let mut updated_story = existing_story.clone();
    updated_story.insert("chapters".to_string(), json!(next_chapters));
    updated_story.insert("chapter_summaries".to_string(), json!(next_summaries));
    updated_story.insert(
        "chapter_previous_versions".to_string(),
        Value::Object(previous_versions),
    );
    updated_story.insert("final_manuscript".to_string(), json!(final_manuscript));
    updated_story.insert("current_chapter_draft".to_string(), json!(current_draft));

    let mut final_story = apply_story_metadata(
        &existing_story,
        &updated_story,
        None,
        None,
        &state.base_config.workflow_mode,
    );
    if let Err(e) = write_story_file(&path, &mut final_story, &state.task_registry) {
        return app_error_response(e);
    }

    final_story.insert("id".to_string(), json!(safe_id));
    final_story.insert("story_id".to_string(), json!(safe_id));
    final_story.insert("rewritten_chapter_index".to_string(), json!(chapter_index));
    final_story.insert("affects_later_chapters".to_string(), json!(affects_later));
    json_response(StatusCode::OK, Value::Object(final_story))
}

pub async fn handle_chapter_rollback(
    State(state): State<Arc<AppState>>,
    AxumPath((story_id, raw_index)): AxumPath<(String, String)>,
    body: Bytes,
) -> Response {
    let (safe_id, path) = match validated_story_path(&state.results_dir, &story_id) {
        Ok(v) => v,
        Err(e) => return app_error_response(e),
    };
    let chapter_index = match parse_chapter_index(&raw_index) {
        Ok(i) => i,
        Err(e) => return app_error_response(e),
    };
    let payload = if body.iter().all(|b| b.is_ascii_whitespace()) {
        Map::new()
    } else {
        match parse_json_object(&body) {
            Ok(p) => p,
            Err(resp) => return resp,
        }
    };

    let _lease = match StoryWriteLease::try_acquire(
        Arc::clone(&state.task_registry),
        &safe_id,
        "rollback",
    ) {
        Ok(l) => l,
        Err(_) => {
            return app_error_response(AppError::Conflict {
                message: "该作品正在续写或保存中，请等待当前操作完成后再恢复版本。".to_string(),
                code: "story_locked".to_string(),
                current_updated_at: None,
                current_chapter_count: None,
            });
        }
    };

    if !path.exists() {
        return error_response(StatusCode::NOT_FOUND, "Story not found");
    }
    let existing_story = match read_story_file(&path) {
        Ok(s) => s,
        Err(e) => return app_error_response(e),
    };
    let existing_chapters = get_story_chapters(&existing_story);
    if chapter_index >= existing_chapters.len() {
        return error_response(StatusCode::BAD_REQUEST, "Chapter index out of range.");
    }
    let locked_chapters = normalize_locked_chapters(
        existing_story.get("locked_chapters"),
        existing_chapters.len(),
    );
    if locked_chapters.contains(&chapter_index) {
        return chapter_locked_response(chapter_index, &locked_chapters);
    }
    if let Err(e) = check_version_conflict(&existing_story, &payload) {
        return app_error_response(e);
    }

    let mut previous_versions = normalize_chapter_previous_versions(
        existing_story.get("chapter_previous_versions"),
        existing_chapters.len(),
    );
    let key = chapter_index.to_string();
    let (prev_text, prev_summary) = match previous_versions.get(&key).and_then(|v| v.as_object()) {
        Some(obj) => (
            normalize_chapter_text(get_str_field(obj, "text")),
            get_str_field(obj, "summary").trim().to_string(),
        ),
        None => (String::new(), String::new()),
    };
    if prev_text.is_empty() {
        return json_response(
            StatusCode::NOT_FOUND,
            json!({
                "error": "该章节暂无可恢复的上一版本。",
                "code": "no_previous_version",
            }),
        );
    }

    let existing_summaries = get_story_summaries(&existing_story, &existing_chapters);
    let mut next_chapters = existing_chapters;
    next_chapters[chapter_index] = prev_text.clone();
    let mut next_summaries = existing_summaries;
    next_summaries[chapter_index] = if !prev_summary.is_empty() {
        prev_summary
    } else {
        summarize_chapter_fallback(&prev_text, 360)
    };
    previous_versions.remove(&key);
    let current_draft = next_chapters.last().cloned().unwrap_or_default();
    let final_manuscript = render_manuscript(&next_chapters);

    let mut updated_story = existing_story.clone();
    updated_story.insert("chapters".to_string(), json!(next_chapters));
    updated_story.insert("chapter_summaries".to_string(), json!(next_summaries));
    updated_story.insert(
        "chapter_previous_versions".to_string(),
        Value::Object(previous_versions),
    );
    updated_story.insert("final_manuscript".to_string(), json!(final_manuscript));
    updated_story.insert("current_chapter_draft".to_string(), json!(current_draft));

    let mut final_story = apply_story_metadata(
        &existing_story,
        &updated_story,
        None,
        None,
        &state.base_config.workflow_mode,
    );
    if let Err(e) = write_story_file(&path, &mut final_story, &state.task_registry) {
        return app_error_response(e);
    }

    final_story.insert("id".to_string(), json!(safe_id));
    final_story.insert("story_id".to_string(), json!(safe_id));
    final_story.insert(
        "rolled_back_chapter_index".to_string(),
        json!(chapter_index),
    );
    json_response(StatusCode::OK, Value::Object(final_story))
}

pub async fn handle_chapter_invalid_subroute() -> Response {
    error_response(
        StatusCode::BAD_REQUEST,
        "Invalid chapter endpoint or index.",
    )
}

fn sse_response<S>(stream: S) -> Response
where
    S: Stream<Item = Result<SseEvent, Infallible>> + Send + 'static,
{
    let mut headers = HeaderMap::new();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    (headers, Sse::new(stream)).into_response()
}
