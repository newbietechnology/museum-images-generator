use crate::features::thumbnail::dto::{
    WARNING_VLM_MISSING_HEURISTIC_FALLBACK, YT_MAX_BLUEPRINT_COUNT, YT_MIN_BLUEPRINT_COUNT,
    YtAiEditRequest, YtAiEditResult, YtBlueprintFacePlacement, YtBlueprintPlanRequest,
    YtBlueprintPlanResult, YtBlueprintTemplateId, YtCanvasAspect, YtColorGrade, YtMetadata,
    YtThumbnailBlueprint, YtTranscript, YtVlmLanguage,
};
use crate::model::error::AppError;
use crate::services::logger::{LogLevel, log_backend};
use crate::services::vlm_runtime::{
    DEFAULT_VLM_TIMEOUT_SECS, VlmInferenceRequest, VlmProcessRunner, VlmRuntimeCore,
};
use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Maximum character budget for the condensed description/chapters/captions context (~500 tokens).
pub const MAX_CONTEXT_SNIPPET_CHARS: usize = 2000;
const MAX_CUSTOM_INSTRUCTIONS_CHARS: usize = 600;
const DEFAULT_ACCENT_HEX: &str = "#FACC15";
const FALLBACK_ACCENTS: &[&str] = &["#FACC15", "#38BDF8", "#F97316", "#22C55E", "#F43F5E"];

/// Builds a bounded ~500-token context summary from video description, chapters, and captions.
pub fn build_context_snippet(
    metadata: &YtMetadata,
    transcript: &YtTranscript,
    max_chars: usize,
) -> String {
    let mut sections: Vec<String> = Vec::new();

    if !metadata.chapters.is_empty() {
        let chapters: Vec<String> = metadata
            .chapters
            .iter()
            .take(8)
            .map(|ch| ch.title.trim())
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .collect();
        if !chapters.is_empty() {
            sections.push(format!("Chapters: {}", chapters.join(" | ")));
        }
    }

    let desc = collapse_whitespace(&metadata.description);
    if !desc.is_empty() {
        sections.push(format!("Description: {}", truncate_chars(&desc, 600)));
    }

    let captions = collapse_whitespace(&transcript.full_text);
    if !captions.is_empty() {
        sections.push(format!("Captions: {}", truncate_chars(&captions, 1100)));
    }

    let joined = sections.join("\n");
    truncate_chars(&joined, max_chars.max(64))
}

/// Builds Prompt Template A (`inference-pipelines.md` §4) for multi-output Thumbnail Blueprints.
pub fn build_blueprint_prompts(req: &YtBlueprintPlanRequest) -> (String, String) {
    let requested = req
        .output_count
        .clamp(YT_MIN_BLUEPRINT_COUNT, YT_MAX_BLUEPRINT_COUNT);
    let candidate_count = req.candidates.len().max(1);
    let lang = req.language.as_str();
    let context_snippet =
        build_context_snippet(&req.metadata, &req.transcript, MAX_CONTEXT_SNIPPET_CHARS);
    let custom_instructions = {
        let cleaned = collapse_whitespace(&req.custom_instructions);
        if cleaned.is_empty() {
            "none".to_string()
        } else {
            truncate_chars(&cleaned, MAX_CUSTOM_INSTRUCTIONS_CHARS)
        }
    };

    let system = "You are a YouTube thumbnail strategist. Output valid JSON only. No markdown or commentary.".to_string();
    let user = format!(
        "Video Title: \"{}\"\n\
Language: \"{}\"\n\
Context & Captions Summary: \"{}\"\n\
Custom Instructions: \"{}\"\n\
Custom User Face Provided: {}\n\
Requested Variants: {}\n\
Attached are {} candidate video frames indexed 0..{}.\n\
Return JSON with exactly {} distinct thumbnail blueprints:\n\
{{\n\
  \"concepts\": [\n\
    {{\n\
      \"frame_index\": 0,\n\
      \"headline\": \"2-5 punchy words in {}\",\n\
      \"template_id\": \"bold_left | bold_right | split_reaction | center_drama\",\n\
      \"face_placement\": \"left | right | none\",\n\
      \"color_grade\": \"vibrant | cinematic_warm | high_contrast | cool_tech\",\n\
      \"accent_hex\": \"#RRGGBB\"\n\
    }}\n\
  ]\n\
}}",
        escape_prompt_quotes(&req.metadata.title),
        lang,
        escape_prompt_quotes(&context_snippet),
        escape_prompt_quotes(&custom_instructions),
        req.has_custom_face,
        requested,
        candidate_count,
        candidate_count.saturating_sub(1),
        requested,
        req.language.display_name(),
    );

    (system, user)
}

/// Builds Prompt Template B (`Edit With AI`) to mutate an active thumbnail blueprint (`FR-YT-07`).
pub fn build_ai_edit_prompts(
    req: &YtAiEditRequest,
    context_snippet: Option<&str>,
) -> (String, String) {
    let aspect_label = match req.aspect_ratio {
        YtCanvasAspect::Landscape16x9 => "16:9 (1280x720)",
        YtCanvasAspect::Portrait9x16 => "9:16 (720x1280 Shorts)",
    };
    let current_json = serde_json::to_string(&req.blueprint).unwrap_or_else(|_| "{}".to_string());
    let context = context_snippet
        .map(|s| truncate_chars(&collapse_whitespace(s), 600))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "none".to_string());
    let instruction = truncate_chars(
        &collapse_whitespace(&req.instruction),
        MAX_CUSTOM_INSTRUCTIONS_CHARS,
    );

    let system =
        "You are a YouTube thumbnail art director. Return one updated blueprint as valid JSON only."
            .to_string();
    let user = format!(
        "Current Thumbnail Blueprint JSON: {}\n\
Target Aspect Ratio: {}\n\
Language: \"{}\"\n\
Custom User Face Provided: {}\n\
Video Context: \"{}\"\n\
Refinement Instruction: \"{}\"\n\
Return one updated JSON object with keys: frame_index, headline (2-5 punchy words in {}), template_id (bold_left | bold_right | split_reaction | center_drama), face_placement (left | right | none), color_grade (vibrant | cinematic_warm | high_contrast | cool_tech), accent_hex (#RRGGBB).",
        current_json,
        aspect_label,
        req.language.as_str(),
        req.has_custom_face,
        escape_prompt_quotes(&context),
        escape_prompt_quotes(&instruction),
        req.language.display_name(),
    );

    (system, user)
}

/// Builds Prompt Template B (`Generate Video Title`) returning 3–5 YouTube titles (`FR-YT-07`).
pub fn build_video_titles_prompts(
    video_title: &str,
    context_snippet: &str,
    thumbnail_headline: &str,
    language: YtVlmLanguage,
) -> (String, String) {
    let context = truncate_chars(&collapse_whitespace(context_snippet), 1000);
    let headline = truncate_chars(&collapse_whitespace(thumbnail_headline), 120);

    let system =
        "You are a YouTube title strategist. Output valid JSON only with a \"titles\" string array."
            .to_string();
    let user = format!(
        "Original Video Title: \"{}\"\n\
Active Thumbnail Headline: \"{}\"\n\
Language: \"{}\"\n\
Video Context: \"{}\"\n\
Return JSON with 3 to 5 distinct high-CTR YouTube video titles in {} (each under 90 characters):\n\
{{\"titles\": [\"Title 1\", \"Title 2\", \"Title 3\"]}}",
        escape_prompt_quotes(video_title),
        escape_prompt_quotes(&headline),
        language.as_str(),
        escape_prompt_quotes(&context),
        language.display_name(),
    );

    (system, user)
}

/// Extracts the outermost balanced JSON object or array from raw VLM stdout (stripping markdown fences).
pub fn extract_json_block(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let bytes = trimmed.as_bytes();
    let start = bytes.iter().position(|&b| b == b'{' || b == b'[')?;
    let open = bytes[start];
    let close = if open == b'{' { b'}' } else { b']' };

    let mut depth: usize = 0;
    let mut in_string = false;
    let mut escaped = false;

    for (offset, &b) in bytes[start..].iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            c if c == open => depth += 1,
            c if c == close => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&trimmed[start..=start + offset]);
                }
            }
            _ => {}
        }
    }

    None
}

/// Parses raw VLM output into exactly `requested_count` (`1..=10`) validated [`YtThumbnailBlueprint`]s.
pub fn parse_and_normalize_blueprints(
    raw: &str,
    requested_count: usize,
    candidate_count: usize,
    has_custom_face: bool,
    video_title: &str,
    language: YtVlmLanguage,
) -> Result<Vec<YtThumbnailBlueprint>, AppError> {
    let target = requested_count.clamp(YT_MIN_BLUEPRINT_COUNT, YT_MAX_BLUEPRINT_COUNT);
    let max_frame_idx = candidate_count.saturating_sub(1);

    let json_slice = extract_json_block(raw).ok_or_else(|| {
        AppError::ErrValidation("VLM output did not contain a valid JSON payload".to_string())
    })?;
    let parsed: Value = serde_json::from_str(json_slice).map_err(|err| {
        AppError::ErrValidation(format!("Failed to parse VLM blueprint JSON: {err}"))
    })?;

    let items = if let Some(arr) = parsed.get("concepts").and_then(Value::as_array) {
        arr.clone()
    } else if let Some(arr) = parsed.get("blueprints").and_then(Value::as_array) {
        arr.clone()
    } else if let Some(arr) = parsed.as_array() {
        arr.clone()
    } else {
        return Err(AppError::ErrValidation(
            "VLM blueprint JSON is missing a 'concepts' array".to_string(),
        ));
    };

    let mut normalized = Vec::with_capacity(target);
    for (slot, item) in items.iter().take(target).enumerate() {
        normalized.push(normalize_single_blueprint(
            item,
            slot,
            max_frame_idx,
            has_custom_face,
            video_title,
            language,
        ));
    }

    while normalized.len() < target {
        let slot = normalized.len();
        normalized.push(synthesize_fallback_blueprint(
            slot,
            candidate_count.max(1),
            has_custom_face,
            video_title,
            language,
        ));
    }

    Ok(normalized)
}

/// Parses and validates a single mutated blueprint returned by `Edit With AI`.
pub fn parse_and_normalize_ai_edit_blueprint(
    raw: &str,
    current: &YtThumbnailBlueprint,
    max_frame_index: usize,
    has_custom_face: bool,
) -> Result<YtThumbnailBlueprint, AppError> {
    let json_slice = extract_json_block(raw).ok_or_else(|| {
        AppError::ErrValidation("Edit With AI output did not contain valid JSON".to_string())
    })?;
    let parsed: Value = serde_json::from_str(json_slice).map_err(|err| {
        AppError::ErrValidation(format!("Failed to parse Edit With AI JSON: {err}"))
    })?;

    let obj = parsed
        .get("blueprint")
        .or_else(|| parsed.get("concept"))
        .unwrap_or(&parsed);

    if !obj.is_object() {
        return Err(AppError::ErrValidation(
            "Edit With AI JSON must be an object".to_string(),
        ));
    }

    let frame_index = obj
        .get("frame_index")
        .and_then(Value::as_u64)
        .map(|v| (v as usize).min(max_frame_index))
        .unwrap_or_else(|| current.frame_index.min(max_frame_index));

    let headline = obj
        .get("headline")
        .and_then(Value::as_str)
        .map(sanitize_headline)
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| current.headline.clone());

    let template_id = obj
        .get("template_id")
        .and_then(Value::as_str)
        .and_then(YtBlueprintTemplateId::parse)
        .unwrap_or(current.template_id);

    let face_placement = if has_custom_face {
        obj.get("face_placement")
            .and_then(Value::as_str)
            .and_then(YtBlueprintFacePlacement::parse)
            .unwrap_or(current.face_placement)
    } else {
        YtBlueprintFacePlacement::None
    };

    let color_grade = obj
        .get("color_grade")
        .and_then(Value::as_str)
        .and_then(YtColorGrade::parse)
        .unwrap_or(current.color_grade);

    let accent_hex = obj
        .get("accent_hex")
        .and_then(Value::as_str)
        .and_then(normalize_hex_color)
        .unwrap_or_else(|| current.accent_hex.clone());

    Ok(YtThumbnailBlueprint {
        frame_index,
        headline,
        template_id,
        face_placement,
        color_grade,
        accent_hex,
    })
}

/// Parses 3–5 unique, bounded YouTube video titles from VLM JSON output (`FR-YT-07`).
pub fn parse_and_normalize_video_titles(
    raw: &str,
    fallback_title: &str,
    headline: &str,
    language: YtVlmLanguage,
) -> Result<Vec<String>, AppError> {
    let json_slice = extract_json_block(raw).ok_or_else(|| {
        AppError::ErrValidation("Video title VLM output did not contain valid JSON".to_string())
    })?;
    let parsed: Value = serde_json::from_str(json_slice).map_err(|err| {
        AppError::ErrValidation(format!("Failed to parse video titles JSON: {err}"))
    })?;

    let arr = parsed
        .get("titles")
        .and_then(Value::as_array)
        .or_else(|| parsed.as_array())
        .ok_or_else(|| {
            AppError::ErrValidation("Video titles JSON is missing a 'titles' array".to_string())
        })?;

    let mut seen = HashSet::new();
    let mut titles = Vec::new();
    for val in arr {
        if let Some(s) = val.as_str() {
            let collapsed = collapse_whitespace(s);
            let cleaned = truncate_chars(collapsed.trim_matches('"'), 100);
            let key = cleaned.to_ascii_lowercase();
            if !cleaned.is_empty() && seen.insert(key) {
                titles.push(cleaned);
                if titles.len() == 5 {
                    break;
                }
            }
        }
    }

    let fallbacks = build_fallback_titles(fallback_title, headline, language);
    for candidate in fallbacks {
        if titles.len() >= 3 {
            break;
        }
        let key = candidate.to_ascii_lowercase();
        if !candidate.is_empty() && seen.insert(key) {
            titles.push(candidate);
        }
    }

    if titles.is_empty() {
        return Err(AppError::ErrValidation(
            "No usable video titles were produced".to_string(),
        ));
    }

    Ok(titles)
}

/// Deterministically plans `1`–`10` Thumbnail Blueprints without a local VLM using ranked
/// heuristic/YuNet candidate frames, chapter/title/transcript hooks, and custom instruction cues (`FR-YT-04`).
pub fn plan_heuristic_blueprints(
    req: &YtBlueprintPlanRequest,
) -> Result<YtBlueprintPlanResult, AppError> {
    if req.candidates.is_empty() {
        return Err(AppError::ErrValidation(
            "At least one candidate video frame is required for blueprint planning".to_string(),
        ));
    }

    let target = req
        .output_count
        .clamp(YT_MIN_BLUEPRINT_COUNT, YT_MAX_BLUEPRINT_COUNT);
    let headline_pool = build_heuristic_headline_pool(req, target);
    let preferred_grade = infer_color_grade_cue(&req.custom_instructions);
    let preferred_face = if req.has_custom_face {
        infer_face_placement_cue(&req.custom_instructions)
    } else {
        None
    };

    let mut concepts = Vec::with_capacity(target);
    for slot in 0..target {
        let frame_index = slot % req.candidates.len();
        let headline = headline_pool
            .get(slot)
            .cloned()
            .unwrap_or_else(|| fallback_headline(&req.metadata.title, slot, req.language));
        let template_id = if req.has_custom_face && slot == 0 {
            YtBlueprintTemplateId::SplitReaction
        } else {
            YtBlueprintTemplateId::ALL[slot % YtBlueprintTemplateId::ALL.len()]
        };
        let face_placement = if req.has_custom_face {
            if slot == 0 {
                preferred_face.unwrap_or(YtBlueprintFacePlacement::Right)
            } else if slot.is_multiple_of(2) {
                YtBlueprintFacePlacement::Right
            } else {
                YtBlueprintFacePlacement::Left
            }
        } else {
            YtBlueprintFacePlacement::None
        };
        let color_grade = if slot == 0 {
            preferred_grade.unwrap_or(YtColorGrade::Vibrant)
        } else {
            let offset = preferred_grade
                .and_then(|g| YtColorGrade::ALL.iter().position(|&c| c == g))
                .unwrap_or(0);
            YtColorGrade::ALL[(offset + slot) % YtColorGrade::ALL.len()]
        };
        let accent_hex = FALLBACK_ACCENTS
            .get(slot % FALLBACK_ACCENTS.len())
            .copied()
            .unwrap_or(DEFAULT_ACCENT_HEX)
            .to_string();

        concepts.push(YtThumbnailBlueprint {
            frame_index,
            headline,
            template_id,
            face_placement,
            color_grade,
            accent_hex,
        });
    }

    Ok(YtBlueprintPlanResult {
        concepts,
        model_id: None,
        used_vlm: false,
        used_cpu_fallback: false,
        warnings: vec![WARNING_VLM_MISSING_HEURISTIC_FALLBACK.to_string()],
    })
}

/// Builds 3–5 deduplicated, bounded (`<= 100` char) fallback video titles in `id` or `en`
/// from video metadata, chapter headings, and active thumbnail headline when no VLM is installed.
pub fn build_heuristic_video_titles(
    metadata: &YtMetadata,
    thumbnail_headline: &str,
    language: YtVlmLanguage,
) -> Vec<String> {
    let mut raw_candidates = build_fallback_titles(&metadata.title, thumbnail_headline, language);
    for chapter in metadata.chapters.iter().take(3) {
        let ch = collapse_whitespace(&chapter.title);
        if ch.is_empty() {
            continue;
        }
        let base = collapse_whitespace(&metadata.title);
        let title = match language {
            YtVlmLanguage::Id => truncate_chars(&format!("{ch}: {base}"), 95),
            YtVlmLanguage::En => truncate_chars(&format!("{ch} — {base}"), 95),
        };
        raw_candidates.push(title);
    }

    let mut seen = HashSet::new();
    let mut titles = Vec::new();
    for candidate in raw_candidates {
        let cleaned = truncate_chars(collapse_whitespace(&candidate).trim(), 100);
        let key = cleaned.to_ascii_lowercase();
        if !cleaned.is_empty() && seen.insert(key) {
            titles.push(cleaned);
            if titles.len() == 5 {
                break;
            }
        }
    }
    titles
}

/// Runs the local `llama.cpp` VLM to produce `1`–`10` structured Thumbnail Blueprints
/// and releases the VLM context immediately upon return or cancellation (`FR-YT-04`).
/// Falls back deterministically to [`plan_heuristic_blueprints`] when no VLM model or runtime is installed.
pub async fn plan_thumbnail_blueprints<R: VlmProcessRunner>(
    vlm: &VlmRuntimeCore<R>,
    req: &YtBlueprintPlanRequest,
    cancel: &CancellationToken,
) -> Result<YtBlueprintPlanResult, AppError> {
    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }
    if req.candidates.is_empty() {
        return Err(AppError::ErrValidation(
            "At least one candidate video frame is required for VLM blueprint planning".to_string(),
        ));
    }

    if !vlm.is_available(req.model_id.as_deref()) {
        log_backend(
            LogLevel::Info,
            "features::thumbnail::vlm",
            Some("/thumbnail"),
            "No local VLM model/runtime installed; using deterministic heuristic blueprint fallback",
        );
        return plan_heuristic_blueprints(req);
    }

    let (system_prompt, user_prompt) = build_blueprint_prompts(req);
    let image_paths: Vec<PathBuf> = req.candidates.iter().map(|c| c.path.clone()).collect();
    let max_tokens = (200 + (req.output_count.clamp(1, 10) as u32) * 95).min(1536);

    let output = match vlm
        .infer(
            &VlmInferenceRequest {
                model_id: req.model_id.clone(),
                system_prompt,
                user_prompt,
                image_paths,
                max_tokens,
                temperature: 0.35,
                timeout: Duration::from_secs(DEFAULT_VLM_TIMEOUT_SECS),
            },
            cancel,
        )
        .await
    {
        Ok(out) => out,
        Err(AppError::ErrModelMissing(_)) => {
            log_backend(
                LogLevel::Info,
                "features::thumbnail::vlm",
                Some("/thumbnail"),
                "VLM model/runtime unavailable at inference time; falling back to heuristic blueprints",
            );
            return plan_heuristic_blueprints(req);
        }
        Err(err) => return Err(err),
    };

    let mut warnings = Vec::new();
    if output.used_cpu_fallback {
        warnings.push("vlm_cpu_fallback".to_string());
    }
    if !output.used_multimodal {
        warnings.push("vlm_text_only_no_mmproj".to_string());
    }

    let concepts = match parse_and_normalize_blueprints(
        &output.text,
        req.output_count,
        req.candidates.len(),
        req.has_custom_face,
        &req.metadata.title,
        req.language,
    ) {
        Ok(parsed) => parsed,
        Err(_) => {
            warnings.push("vlm_json_parse_fallback".to_string());
            let target = req
                .output_count
                .clamp(YT_MIN_BLUEPRINT_COUNT, YT_MAX_BLUEPRINT_COUNT);
            (0..target)
                .map(|slot| {
                    synthesize_fallback_blueprint(
                        slot,
                        req.candidates.len(),
                        req.has_custom_face,
                        &req.metadata.title,
                        req.language,
                    )
                })
                .collect()
        }
    };

    Ok(YtBlueprintPlanResult {
        concepts,
        model_id: Some(output.model_id),
        used_vlm: true,
        used_cpu_fallback: output.used_cpu_fallback,
        warnings,
    })
}

/// Runs `Edit With AI` via local `llama.cpp` VLM to mutate an active thumbnail blueprint
/// and immediately unloads the VLM context (`FR-YT-07`).
pub async fn edit_thumbnail_blueprint_with_ai<R: VlmProcessRunner>(
    vlm: &VlmRuntimeCore<R>,
    req: &YtAiEditRequest,
    context_snippet: Option<&str>,
    cancel: &CancellationToken,
) -> Result<YtAiEditResult, AppError> {
    if req.instruction.trim().is_empty() {
        return Err(AppError::ErrValidation(
            "Edit With AI instruction must not be empty".to_string(),
        ));
    }

    let (system_prompt, user_prompt) = build_ai_edit_prompts(req, context_snippet);
    let image_paths = req
        .preview_path
        .iter()
        .filter(|p| p.is_file())
        .cloned()
        .collect();

    let output = vlm
        .infer(
            &VlmInferenceRequest {
                model_id: req.model_id.clone(),
                system_prompt,
                user_prompt,
                image_paths,
                max_tokens: 384,
                temperature: 0.3,
                timeout: Duration::from_secs(DEFAULT_VLM_TIMEOUT_SECS),
            },
            cancel,
        )
        .await?;

    let mutated = parse_and_normalize_ai_edit_blueprint(
        &output.text,
        &req.blueprint,
        req.blueprint.frame_index,
        req.has_custom_face,
    )?;
    let (width, height) = req.aspect_ratio.dimensions();

    Ok(YtAiEditResult {
        blueprint: mutated,
        output_path: None,
        width,
        height,
        size_bytes: 0,
        model_id: output.model_id,
        used_cpu_fallback: output.used_cpu_fallback,
    })
}

/// Generates 3–5 high-CTR YouTube video titles via local `llama.cpp` VLM (`FR-YT-07`),
/// falling back deterministically when no local VLM model/runtime is installed.
pub async fn generate_video_titles_with_vlm<R: VlmProcessRunner>(
    vlm: &VlmRuntimeCore<R>,
    video_title: &str,
    context_snippet: &str,
    thumbnail_headline: &str,
    language: YtVlmLanguage,
    model_id: Option<&str>,
    cancel: &CancellationToken,
) -> Result<Vec<String>, AppError> {
    if cancel.is_cancelled() {
        return Err(AppError::ErrCancelled);
    }
    if !vlm.is_available(model_id) {
        return Ok(build_fallback_titles(
            video_title,
            thumbnail_headline,
            language,
        ));
    }

    let (system_prompt, user_prompt) =
        build_video_titles_prompts(video_title, context_snippet, thumbnail_headline, language);

    let output = match vlm
        .infer(
            &VlmInferenceRequest {
                model_id: model_id.map(str::to_string),
                system_prompt,
                user_prompt,
                image_paths: Vec::new(),
                max_tokens: 256,
                temperature: 0.5,
                timeout: Duration::from_secs(DEFAULT_VLM_TIMEOUT_SECS),
            },
            cancel,
        )
        .await
    {
        Ok(out) => out,
        Err(AppError::ErrModelMissing(_)) => {
            return Ok(build_fallback_titles(
                video_title,
                thumbnail_headline,
                language,
            ));
        }
        Err(err) => return Err(err),
    };

    parse_and_normalize_video_titles(&output.text, video_title, thumbnail_headline, language)
}

fn normalize_single_blueprint(
    item: &Value,
    slot: usize,
    max_frame_idx: usize,
    has_custom_face: bool,
    video_title: &str,
    language: YtVlmLanguage,
) -> YtThumbnailBlueprint {
    let frame_index = item
        .get("frame_index")
        .and_then(Value::as_u64)
        .map(|v| (v as usize).min(max_frame_idx))
        .unwrap_or_else(|| slot % (max_frame_idx + 1));

    let headline = item
        .get("headline")
        .and_then(Value::as_str)
        .map(sanitize_headline)
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| fallback_headline(video_title, slot, language));

    let template_id = item
        .get("template_id")
        .and_then(Value::as_str)
        .and_then(YtBlueprintTemplateId::parse)
        .unwrap_or(YtBlueprintTemplateId::ALL[slot % YtBlueprintTemplateId::ALL.len()]);

    let face_placement = if has_custom_face {
        item.get("face_placement")
            .and_then(Value::as_str)
            .and_then(YtBlueprintFacePlacement::parse)
            .unwrap_or(if slot.is_multiple_of(2) {
                YtBlueprintFacePlacement::Right
            } else {
                YtBlueprintFacePlacement::Left
            })
    } else {
        YtBlueprintFacePlacement::None
    };

    let color_grade = item
        .get("color_grade")
        .and_then(Value::as_str)
        .and_then(YtColorGrade::parse)
        .unwrap_or(YtColorGrade::ALL[slot % YtColorGrade::ALL.len()]);

    let accent_hex = item
        .get("accent_hex")
        .and_then(Value::as_str)
        .and_then(normalize_hex_color)
        .unwrap_or_else(|| FALLBACK_ACCENTS[slot % FALLBACK_ACCENTS.len()].to_string());

    YtThumbnailBlueprint {
        frame_index,
        headline,
        template_id,
        face_placement,
        color_grade,
        accent_hex,
    }
}

fn synthesize_fallback_blueprint(
    slot: usize,
    candidate_count: usize,
    has_custom_face: bool,
    video_title: &str,
    language: YtVlmLanguage,
) -> YtThumbnailBlueprint {
    YtThumbnailBlueprint {
        frame_index: slot % candidate_count.max(1),
        headline: fallback_headline(video_title, slot, language),
        template_id: YtBlueprintTemplateId::ALL[slot % YtBlueprintTemplateId::ALL.len()],
        face_placement: if has_custom_face {
            if slot.is_multiple_of(2) {
                YtBlueprintFacePlacement::Right
            } else {
                YtBlueprintFacePlacement::Left
            }
        } else {
            YtBlueprintFacePlacement::None
        },
        color_grade: YtColorGrade::ALL[slot % YtColorGrade::ALL.len()],
        accent_hex: FALLBACK_ACCENTS
            .get(slot % FALLBACK_ACCENTS.len())
            .copied()
            .unwrap_or(DEFAULT_ACCENT_HEX)
            .to_string(),
    }
}

fn push_unique_hook(raw: &str, seen: &mut HashSet<String>, pool: &mut Vec<String>) {
    let words: Vec<&str> = raw
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty())
        .take(4)
        .collect();
    if words.is_empty() {
        return;
    }
    let hook = truncate_chars(&words.join(" ").to_uppercase(), 42);
    let key = hook.to_ascii_lowercase();
    if !hook.is_empty() && seen.insert(key) {
        pool.push(hook);
    }
}

fn build_heuristic_headline_pool(req: &YtBlueprintPlanRequest, target: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut pool = Vec::with_capacity(target);

    for chapter in &req.metadata.chapters {
        push_unique_hook(&chapter.title, &mut seen, &mut pool);
    }

    let title_words: Vec<&str> = req
        .metadata
        .title
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| w.len() >= 2)
        .collect();
    if !title_words.is_empty() {
        for start in (0..title_words.len()).step_by(2) {
            let chunk: Vec<&str> = title_words.iter().skip(start).take(4).copied().collect();
            if !chunk.is_empty() {
                push_unique_hook(&chunk.join(" "), &mut seen, &mut pool);
            }
        }
    }

    if pool.len() < target && !req.transcript.full_text.trim().is_empty() {
        for sentence in req
            .transcript
            .full_text
            .split(['.', '!', '?'])
            .filter(|s| !s.trim().is_empty())
            .take(target)
        {
            push_unique_hook(sentence, &mut seen, &mut pool);
        }
    }

    let mut slot = 0;
    while pool.len() < target {
        let candidate = fallback_headline(&req.metadata.title, slot, req.language);
        let key = candidate.to_ascii_lowercase();
        if seen.insert(key) {
            pool.push(candidate);
        } else {
            pool.push(match req.language {
                YtVlmLanguage::Id => format!("SOROTAN #{}", pool.len() + 1),
                YtVlmLanguage::En => format!("TOP PICK #{}", pool.len() + 1),
            });
        }
        slot += 1;
    }

    pool
}

fn instruction_tokens(instructions: &str) -> Vec<String> {
    instructions
        .to_ascii_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|tok| !tok.is_empty())
        .map(str::to_string)
        .collect()
}

fn infer_color_grade_cue(instructions: &str) -> Option<YtColorGrade> {
    let tokens = instruction_tokens(instructions);
    let has = |word: &str| tokens.iter().any(|t| t == word);
    if has("warm") || has("cinematic") || has("hangat") {
        return Some(YtColorGrade::CinematicWarm);
    }
    if has("cool") || has("tech") || has("blue") || has("biru") {
        return Some(YtColorGrade::CoolTech);
    }
    if has("contrast") || has("kontras") || has("dramatic") || has("dark") || has("gelap") {
        return Some(YtColorGrade::HighContrast);
    }
    if has("vibrant") || has("cerah") || has("pop") {
        return Some(YtColorGrade::Vibrant);
    }
    None
}

fn infer_face_placement_cue(instructions: &str) -> Option<YtBlueprintFacePlacement> {
    let tokens = instruction_tokens(instructions);
    let has = |word: &str| tokens.iter().any(|t| t == word);
    if has("left") || has("kiri") {
        return Some(YtBlueprintFacePlacement::Left);
    }
    if has("right") || has("kanan") {
        return Some(YtBlueprintFacePlacement::Right);
    }
    None
}

fn fallback_headline(video_title: &str, slot: usize, language: YtVlmLanguage) -> String {
    let words: Vec<&str> = video_title
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty())
        .collect();
    if words.len() >= 2 {
        let start = (slot * 2) % words.len();
        let picked: Vec<&str> = words
            .iter()
            .cycle()
            .skip(start)
            .take(words.len().min(4))
            .copied()
            .collect();
        return picked.join(" ").to_uppercase();
    }
    match language {
        YtVlmLanguage::Id => format!("SOROTAN #{}", slot + 1),
        YtVlmLanguage::En => format!("MUST WATCH #{}", slot + 1),
    }
}

fn build_fallback_titles(
    fallback_title: &str,
    headline: &str,
    language: YtVlmLanguage,
) -> Vec<String> {
    let base = collapse_whitespace(fallback_title);
    let hook = collapse_whitespace(headline);
    match language {
        YtVlmLanguage::Id => vec![
            if !hook.is_empty() && !base.is_empty() {
                truncate_chars(&format!("{hook} — {base}"), 95)
            } else {
                truncate_chars(&base, 95)
            },
            truncate_chars(&format!("Wajib Tahu: {base}"), 95),
            truncate_chars(&format!("Review Lengkap {base}"), 95),
        ],
        YtVlmLanguage::En => vec![
            if !hook.is_empty() && !base.is_empty() {
                truncate_chars(&format!("{hook} — {base}"), 95)
            } else {
                truncate_chars(&base, 95)
            },
            truncate_chars(&format!("Everything About {base}"), 95),
            truncate_chars(&format!("Full Breakdown: {base}"), 95),
        ],
    }
}

fn sanitize_headline(raw: &str) -> String {
    let cleaned = collapse_whitespace(raw)
        .trim_matches(|c: char| c == '"' || c == '\'' || c == '`')
        .to_string();
    let words: Vec<&str> = cleaned.split_whitespace().take(6).collect();
    truncate_chars(&words.join(" "), 48)
}

fn normalize_hex_color(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(format!("#{}", hex.to_ascii_uppercase()))
    } else {
        None
    }
}

fn collapse_whitespace(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn escape_prompt_quotes(raw: &str) -> String {
    collapse_whitespace(raw).replace('"', "'")
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars {
        input.to_string()
    } else {
        input.chars().take(max_chars).collect()
    }
}
