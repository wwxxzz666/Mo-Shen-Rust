//! Canonical manuscript formatting, UTF-8 safe slicing, and completion checks.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Map, Value};

use crate::error::{AppError, AppResult};
use crate::orchestration::state::StoryState;

fn chapter_heading_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)^\s{0,3}#{0,3}\s*(?:chapter\s+\d+|第\s*[0-9一二三四五六七八九十百千]+\s*章)\b.*$",
        )
        .expect("valid chapter heading regex")
    })
}

fn chapter_beats_section_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^\s{0,3}##\s+chapter\s+beats\s*:?\s*$")
            .expect("valid chapter beats section regex")
    })
}

fn major_heading_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s{0,3}#{1,2}\s+\S").expect("valid major heading regex"))
}

fn outline_beat_heading_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)^\s{0,3}(?:#{2,6}\s*(?:chapter\s+\d+|第\s*[0-9一二三四五六七八九十百千]+\s*章)(?:\s*[:：\-—.\s].*)?|(?:chapter\s+\d+|第\s*[0-9一二三四五六七八九十百千]+\s*章)\s*(?:[:：\-—].*|$))\s*$",
        )
        .expect("valid outline beat heading regex")
    })
}

fn beat_prefix_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)^(?:chapter\s+\d+|第\s*[0-9一二三四五六七八九十百千]+\s*章)(?:\s*[:：\-—]\s*(.*)|\s+(.*)|\s*)?$",
        )
        .expect("valid beat prefix regex")
    })
}

fn bullet_prefix_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*[-*•]\s+").expect("valid bullet prefix regex"))
}

fn heading_hash_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^#{1,6}\s*").expect("valid heading hash regex"))
}

fn normalize_multiline(value: &str) -> String {
    value
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_string()
}

fn normalize_beat_slice(chapter_beats: &[String]) -> Vec<String> {
    chapter_beats
        .iter()
        .map(|s| normalize_multiline(s))
        .filter(|s| !s.is_empty())
        .collect()
}

/// Safely take the first `max_chars` Unicode scalar values from `s`.
pub fn take_first_chars(s: &str, max_chars: usize) -> &str {
    if max_chars == 0 {
        return "";
    }
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => &s[..idx],
        None => s,
    }
}

/// Safely take the last `max_chars` Unicode scalar values from `s`.
pub fn take_last_chars(s: &str, max_chars: usize) -> &str {
    if max_chars == 0 {
        return "";
    }
    let total = s.chars().count();
    if total <= max_chars {
        return s;
    }
    let skip = total - max_chars;
    match s.char_indices().nth(skip) {
        Some((idx, _)) => &s[idx..],
        None => "",
    }
}

/// Remove wrapper noise while keeping the chapter's internal Markdown.
pub fn normalize_chapter_text(text: &str) -> String {
    let value = text.replace("\r\n", "\n");
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut lines: Vec<&str> = trimmed.split('\n').collect();
    while !lines.is_empty() && lines[0].trim().is_empty() {
        lines.remove(0);
    }
    if lines.len() > 1 && chapter_heading_regex().is_match(lines[0].trim()) {
        lines.remove(0);
    }
    while !lines.is_empty() && lines[0].trim().is_empty() {
        lines.remove(0);
    }
    lines.join("\n").trim().to_string()
}

/// Render every chapter once with stable Markdown headings.
pub fn render_manuscript(chapters: &[String]) -> String {
    let mut rendered = Vec::with_capacity(chapters.len());
    for (idx, chapter) in chapters.iter().enumerate() {
        let body = normalize_chapter_text(chapter);
        if !body.is_empty() {
            rendered.push(format!("# Chapter {}\n\n{}", idx + 1, body));
        }
    }
    rendered.join("\n\n")
}

/// Preserve both opening and closing beats when no reviewer summary exists.
pub fn summarize_chapter_fallback(chapter: &str, max_chars: usize) -> String {
    let text = normalize_chapter_text(chapter);
    if text.is_empty() {
        return String::new();
    }
    let char_len = text.chars().count();
    if char_len <= max_chars {
        return text;
    }
    let separator = "\n...\n";
    let sep_len = separator.chars().count();
    if max_chars <= sep_len + 2 {
        return take_first_chars(&text, max_chars).trim().to_string();
    }
    let budget = max_chars - sep_len;
    let head_len = budget / 2;
    let tail_len = budget - head_len;
    let head = take_first_chars(&text, head_len).trim_end();
    let tail = take_last_chars(&text, tail_len).trim_start();
    format!("{head}{separator}{tail}")
}

/// Normalize confirmed style reference text at ingress (max 1200 Unicode chars by default).
pub fn normalize_style_reference(value: &str, max_chars: usize) -> String {
    let cleaned = value.replace("\r\n", "\n");
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    take_first_chars(trimmed, max_chars).trim().to_string()
}

/// Keep the archive useful even when a fast workflow has no reviewer.
pub fn ensure_chapter_summaries(chapters: &[String], summaries: &[String]) -> Vec<String> {
    let mut result = Vec::with_capacity(chapters.len());
    for (idx, chapter) in chapters.iter().enumerate() {
        let existing = summaries
            .get(idx)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());
        match existing {
            Some(summary) => result.push(summary.to_string()),
            None => result.push(summarize_chapter_fallback(chapter, 360)),
        }
    }
    result
}

/// Return sorted unique valid chapter indices in `[0, chapter_count)`.
pub fn normalize_locked_chapters(value: Option<&Value>, chapter_count: usize) -> Vec<usize> {
    if chapter_count == 0 {
        return Vec::new();
    }
    let Some(items) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut valid = BTreeSet::new();
    for item in items {
        if item.is_boolean() {
            continue;
        }
        if let Some(raw_idx) = item.as_u64() {
            if let Ok(idx) = usize::try_from(raw_idx) {
                if idx < chapter_count {
                    valid.insert(idx);
                }
            }
        }
    }
    valid.into_iter().collect()
}

/// Normalize chapter beat strings, optionally keeping blank positional entries.
pub fn normalize_chapter_beats(value: Option<&Value>, preserve_empty: bool) -> Vec<String> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut beats = Vec::new();
    for item in items {
        let Some(text) = item.as_str() else {
            continue;
        };
        let cleaned = normalize_multiline(text);
        if !cleaned.is_empty() || preserve_empty {
            beats.push(cleaned);
        }
    }
    if preserve_empty && beats.iter().all(|item| item.is_empty()) {
        return Vec::new();
    }
    beats
}

fn extract_beats_section(outline: &str) -> (String, String, String) {
    let lines: Vec<&str> = outline.split('\n').collect();
    let Some(start_idx) = lines
        .iter()
        .position(|line| chapter_beats_section_regex().is_match(line))
    else {
        return (String::new(), outline.to_string(), String::new());
    };

    let end_idx = lines[start_idx + 1..]
        .iter()
        .position(|line| major_heading_regex().is_match(line))
        .map(|offset| start_idx + 1 + offset)
        .unwrap_or(lines.len());

    let preamble = lines[..start_idx].join("\n").trim_end().to_string();
    let body = lines[start_idx + 1..end_idx].join("\n").trim().to_string();
    let suffix = lines[end_idx..].join("\n").trim().to_string();
    (preamble, body, suffix)
}

/// Parse ordered beat blocks from `## Chapter Beats` or the full outline.
pub fn parse_chapter_beats_from_outline(
    plot_outline: &str,
    target_chapters: Option<usize>,
) -> Vec<String> {
    let outline = normalize_multiline(plot_outline);
    if outline.is_empty() {
        return Vec::new();
    }

    let has_beats_section = outline
        .split('\n')
        .any(|line| chapter_beats_section_regex().is_match(line));
    let body = if has_beats_section {
        extract_beats_section(&outline).1
    } else {
        outline
    };
    if body.is_empty() {
        return Vec::new();
    }

    let mut beats = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for raw_line in body.split('\n') {
        let stripped = raw_line.trim();
        if stripped.is_empty() {
            continue;
        }
        if outline_beat_heading_regex().is_match(stripped) {
            if !current.is_empty() {
                beats.push(current.join("\n"));
                current.clear();
            }
            let heading_text = heading_hash_regex()
                .replace(stripped, "")
                .trim()
                .to_string();
            if !heading_text.is_empty() {
                current.push(heading_text);
            }
        } else if !current.is_empty() {
            let item_text = bullet_prefix_regex()
                .replace(stripped, "")
                .trim()
                .to_string();
            if !item_text.is_empty() {
                current.push(item_text);
            }
        }
    }

    if !current.is_empty() {
        beats.push(current.join("\n"));
    }

    if let Some(limit) = target_chapters {
        if limit > 0 {
            beats.truncate(limit);
        }
    }
    beats
}

fn format_beat_markdown(chapter_number: usize, beat: &str) -> Vec<String> {
    let raw_lines: Vec<&str> = beat
        .split('\n')
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if raw_lines.is_empty() {
        return Vec::new();
    }

    let mut block: Vec<String>;
    let body_start: usize;
    if bullet_prefix_regex().is_match(raw_lines[0]) {
        block = vec![format!("### Chapter {chapter_number}")];
        body_start = 0;
    } else {
        let first_line = heading_hash_regex()
            .replace(raw_lines[0], "")
            .trim()
            .to_string();
        let heading = if let Some(caps) = beat_prefix_regex().captures(&first_line) {
            let title = caps
                .get(1)
                .or_else(|| caps.get(2))
                .map(|m| m.as_str().trim())
                .unwrap_or("");
            if title.is_empty() {
                format!("### Chapter {chapter_number}")
            } else {
                format!("### Chapter {chapter_number}: {title}")
            }
        } else {
            format!("### Chapter {chapter_number}: {first_line}")
        };
        block = vec![heading];
        body_start = 1;
    }

    for line in &raw_lines[body_start..] {
        let cleaned = bullet_prefix_regex().replace(line, "").trim().to_string();
        if !cleaned.is_empty() {
            block.push(format!("- {cleaned}"));
        }
    }
    block
}

/// Render outline markdown preserving preamble and suffix around `## Chapter Beats`.
pub fn render_outline_from_beats(plot_outline: &str, chapter_beats: &[String]) -> String {
    let normalized_outline = normalize_multiline(plot_outline);
    let beats = normalize_beat_slice(chapter_beats);
    if beats.is_empty() {
        return normalized_outline;
    }

    let mut beat_lines = vec!["## Chapter Beats".to_string()];
    for (idx, beat) in beats.iter().enumerate() {
        beat_lines.extend(format_beat_markdown(idx + 1, beat));
        beat_lines.push(String::new());
    }
    let beats_section = beat_lines.join("\n").trim_end().to_string();

    if !normalized_outline.is_empty() {
        let lines: Vec<&str> = normalized_outline.split('\n').collect();
        if lines
            .iter()
            .any(|line| chapter_beats_section_regex().is_match(line))
        {
            let (preamble, _, suffix) = extract_beats_section(&normalized_outline);
            return [preamble, beats_section, suffix]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
        }

        if let Some(first_beat_idx) = lines
            .iter()
            .position(|line| outline_beat_heading_regex().is_match(line.trim()))
        {
            let preamble = lines[..first_beat_idx].join("\n").trim_end().to_string();
            return [preamble, beats_section]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
        }

        return format!("{normalized_outline}\n\n{beats_section}");
    }

    beats_section
}

/// Keep `plot_outline` and `chapter_beats` synchronized according to which was edited.
pub fn sync_outline_and_beats(
    plot_outline: Option<&str>,
    chapter_beats: Option<&[String]>,
    fallback_outline: &str,
    fallback_beats: &[String],
    target_chapters: Option<usize>,
) -> (String, Vec<String>) {
    let base_outline = normalize_multiline(fallback_outline);
    let base_beats = normalize_beat_slice(fallback_beats);
    let clean_outline = plot_outline.map(normalize_multiline).unwrap_or_default();
    let clean_beats = chapter_beats.map(normalize_beat_slice).unwrap_or_default();

    let outline_provided = !clean_outline.is_empty();
    let beats_provided = !clean_beats.is_empty();
    let outline_changed = outline_provided && clean_outline != base_outline;

    if beats_provided && (!outline_provided || !outline_changed) {
        let source_outline = if outline_provided {
            &clean_outline
        } else {
            &base_outline
        };
        let synced_outline = render_outline_from_beats(source_outline, &clean_beats);
        return (synced_outline, clean_beats);
    }
    if outline_provided && !beats_provided {
        let parsed_beats = parse_chapter_beats_from_outline(&clean_outline, target_chapters);
        let resolved_beats = if parsed_beats.is_empty() {
            base_beats
        } else {
            parsed_beats
        };
        return (clean_outline, resolved_beats);
    }
    if outline_provided && beats_provided {
        return (clean_outline, clean_beats);
    }
    (base_outline, base_beats)
}

/// Normalize per-chapter previous version snapshots keyed by `"0"`..`"(chapter_count-1)"`.
pub fn normalize_chapter_previous_versions(
    value: Option<&Value>,
    chapter_count: usize,
) -> Map<String, Value> {
    let mut normalized = Map::new();
    if chapter_count == 0 {
        return normalized;
    }
    let Some(entries) = value.and_then(Value::as_object) else {
        return normalized;
    };
    for (raw_key, raw_entry) in entries {
        let valid_key = !raw_key.is_empty()
            && raw_key.bytes().all(|b| b.is_ascii_digit())
            && (raw_key == "0" || !raw_key.starts_with('0'))
            && raw_key
                .parse::<usize>()
                .is_ok_and(|idx| idx < chapter_count);
        if !valid_key {
            continue;
        }
        let Some(entry) = raw_entry.as_object() else {
            continue;
        };
        let text = entry
            .get("text")
            .and_then(Value::as_str)
            .map(normalize_chapter_text)
            .unwrap_or_default();
        if text.is_empty() {
            continue;
        }
        let summary = entry
            .get("summary")
            .and_then(Value::as_str)
            .map(normalize_multiline)
            .unwrap_or_default();
        let saved_at = entry
            .get("saved_at")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let source = entry
            .get("source")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
            .unwrap_or_default();

        normalized.insert(
            raw_key.clone(),
            json!({
                "text": text,
                "summary": summary,
                "saved_at": saved_at,
                "source": source,
            }),
        );
    }
    normalized
}

/// Fail closed so incomplete runs are never reported or saved as complete.
pub fn validate_completed_story(state: &StoryState, expected_chapters: usize) -> AppResult<()> {
    if state.chapters.len() != expected_chapters {
        return Err(AppError::Workflow(format!(
            "Story completed with {} of {} chapters.",
            state.chapters.len(),
            expected_chapters
        )));
    }
    if state
        .chapters
        .iter()
        .any(|chapter| normalize_chapter_text(chapter).is_empty())
    {
        return Err(AppError::Workflow(
            "Story completed with an empty chapter.".to_string(),
        ));
    }
    if state.showrunner_status != "Complete" {
        return Err(AppError::Workflow(
            "Story workflow did not reach a complete editorial decision.".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_locked_chapters() {
        let input = json!([2, 0, true, false, -1, 1.0, 1.5, "1", 5, 2, 0, 3]);
        assert_eq!(normalize_locked_chapters(Some(&input), 4), vec![0, 2, 3]);
        assert_eq!(
            normalize_locked_chapters(Some(&input), 0),
            Vec::<usize>::new()
        );
        assert_eq!(normalize_locked_chapters(None, 3), Vec::<usize>::new());
        assert_eq!(
            normalize_locked_chapters(Some(&json!("bad")), 3),
            Vec::<usize>::new()
        );
    }

    #[test]
    fn test_normalize_chapter_beats() {
        let input = json!(["  line1\r\nline2  ", "", 42, "  \r  ", "beat 2"]);
        assert_eq!(
            normalize_chapter_beats(Some(&input), false),
            vec!["line1\nline2", "beat 2"]
        );
        assert_eq!(
            normalize_chapter_beats(Some(&input), true),
            vec!["line1\nline2", "", "", "beat 2"]
        );
        let all_empty = json!(["", "   ", "\r\n", 123]);
        assert_eq!(
            normalize_chapter_beats(Some(&all_empty), true),
            Vec::<String>::new()
        );
        assert_eq!(normalize_chapter_beats(None, true), Vec::<String>::new());
    }

    #[test]
    fn test_parse_and_render_outline_beats() {
        let outline = "\
## Logline
A harbor mystery.

## chapter beats:
### Chapter 1: Storm
- Objective: Land the ship
* Conflict: Broken mast
• Ending Hook: Bell rings

第2章：黑雾
- Objective: Enter town

## Notes
Keep tone taut.";

        let beats = parse_chapter_beats_from_outline(outline, None);
        assert_eq!(
            beats,
            vec![
                "Chapter 1: Storm\nObjective: Land the ship\nConflict: Broken mast\nEnding Hook: Bell rings",
                "第2章：黑雾\nObjective: Enter town",
            ]
        );
        assert_eq!(parse_chapter_beats_from_outline(outline, Some(1)).len(), 1);

        let rerendered = render_outline_from_beats(
            outline,
            &[
                "### Chapter 1: Gale\n- New hook".to_string(),
                "  ".to_string(),
                "第2章：灯塔\n* Find map".to_string(),
            ],
        );
        assert_eq!(
            rerendered,
            "\
## Logline
A harbor mystery.

## Chapter Beats
### Chapter 1: Gale
- New hook

### Chapter 2: 灯塔
- Find map

## Notes
Keep tone taut."
        );

        let standalone = render_outline_from_beats(
            "## Logline\nShort.\n\nChapter 1: Old\n- Old line",
            &["Arrival\n- Step ashore".to_string()],
        );
        assert_eq!(
            standalone,
            "## Logline\nShort.\n\n## Chapter Beats\n### Chapter 1: Arrival\n- Step ashore"
        );
        assert_eq!(
            render_outline_from_beats("  ## Logline\r\nKeep  ", &[]),
            "## Logline\nKeep"
        );
    }

    #[test]
    fn test_sync_outline_and_beats_four_branches() {
        let base_outline = "## Logline\nBase.\n\n## Chapter Beats\n### Chapter 1: Old\n- A";
        let base_beats = vec!["Chapter 1: Old\nA".to_string()];

        // 1. Beats edited while outline unchanged (or omitted).
        let (out1, beats1) = sync_outline_and_beats(
            Some(base_outline),
            Some(&["Chapter 1: New\nB".to_string()]),
            base_outline,
            &base_beats,
            Some(2),
        );
        assert!(out1.contains("### Chapter 1: New"));
        assert_eq!(beats1, vec!["Chapter 1: New\nB"]);

        // 2. Outline edited without beats -> parse beats (or fall back to base_beats).
        let edited_outline =
            "## Chapter Beats\n### Chapter 1: Alpha\n- X\n\n### Chapter 2: Beta\n- Y";
        let (out2, beats2) = sync_outline_and_beats(
            Some(edited_outline),
            None,
            base_outline,
            &base_beats,
            Some(1),
        );
        assert_eq!(out2, edited_outline);
        assert_eq!(beats2, vec!["Chapter 1: Alpha\nX"]);

        let prose_only = "## Logline\nJust prose.";
        let (out2b, beats2b) =
            sync_outline_and_beats(Some(prose_only), None, base_outline, &base_beats, None);
        assert_eq!(out2b, prose_only);
        assert_eq!(beats2b, base_beats);

        // 3. Both outline changed and beats provided -> keep both as provided.
        let (out3, beats3) = sync_outline_and_beats(
            Some(prose_only),
            Some(&["Custom beat".to_string()]),
            base_outline,
            &base_beats,
            None,
        );
        assert_eq!(out3, prose_only);
        assert_eq!(beats3, vec!["Custom beat"]);

        // 4. Neither provided -> fallback.
        let (out4, beats4) = sync_outline_and_beats(None, None, base_outline, &base_beats, None);
        assert_eq!(out4, base_outline);
        assert_eq!(beats4, base_beats);
    }

    #[test]
    fn test_normalize_chapter_previous_versions() {
        let input = json!({
            "0": {
                "text": "# Chapter 1\n\nHello world.\r\n",
                "summary": "  Line 1\r\nLine 2  ",
                "saved_at": " 2026-01-01T00:00:00Z ",
                "source": " rewrite "
            },
            "01": { "text": "leading zero ignored" },
            "2": { "text": "out of range" },
            "1": { "text": "   " },
            "abc": { "text": "non digit" },
        });
        let result = normalize_chapter_previous_versions(Some(&input), 2);
        assert_eq!(result.len(), 1);
        let entry = result.get("0").unwrap().as_object().unwrap();
        assert_eq!(entry["text"], "Hello world.");
        assert_eq!(entry["summary"], "Line 1\nLine 2");
        assert_eq!(entry["saved_at"], "2026-01-01T00:00:00Z");
        assert_eq!(entry["source"], "rewrite");
        assert!(normalize_chapter_previous_versions(Some(&input), 0).is_empty());
        assert!(normalize_chapter_previous_versions(None, 2).is_empty());
    }
}
