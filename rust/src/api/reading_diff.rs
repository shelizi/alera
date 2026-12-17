use alera_core::reading_diff;
use alera_core::reading_diff::committed_review::{
    prepare_committed_review_with_locale, PreparedReview, ReviewKind, CODE_REVIEW_SCHEMA,
    MAX_REVIEW_REPLY_BYTES,
};

use super::git::{GitChangeArea, GitError};

pub struct ReadingDiffChunk {
    pub index: u32,
    pub raw_diff: Vec<u8>,
    pub numbered_diff: String,
    pub continuation_preamble: Vec<u8>,
}

pub struct ReadingDiffPreparation {
    pub raw_bytes: u64,
    pub schema_version: u32,
    pub rubric_version: String,
    pub plan_schema: String,
    pub chunks: Vec<ReadingDiffChunk>,
}

pub struct ReadingDiffCompileResult {
    pub reading_diff: Vec<u8>,
    pub summary: String,
    pub changed_lines: u32,
    pub retained_changed_lines: u32,
}

pub struct ReadingDiffCompiledChunk {
    pub index: u32,
    pub continuation_preamble: Vec<u8>,
    pub reading_diff: Vec<u8>,
    pub summary: String,
    pub changed_lines: u32,
    pub retained_changed_lines: u32,
}

#[derive(Debug)]
pub struct ReadingDiffError {
    pub message: String,
}

/// Immutable, native-owned Code Review snapshot. Desktop and Host use the
/// same preparation, prompt, source anchors and final validation.
#[flutter_rust_bridge::frb(opaque)]
pub struct ClassicCodeReviewSession {
    prepared: PreparedReview,
}

pub struct ClassicCodeReviewMetadata {
    pub raw_bytes: u32,
    pub digest: String,
    pub skipped_chunks: u32,
    pub output_schema: String,
    pub prompts: Vec<String>,
}

pub fn prepare_classic_code_review(
    diff: Vec<u8>,
    prompt_limit: u32,
    locale: Option<String>,
) -> Result<ClassicCodeReviewSession, ReadingDiffError> {
    Ok(ClassicCodeReviewSession {
        prepared: prepare_committed_review_with_locale(
            diff,
            ReviewKind::CodeReview,
            prompt_limit as usize,
            "",
            locale.as_deref(),
        )?,
    })
}

impl ClassicCodeReviewSession {
    pub fn metadata(&self) -> ClassicCodeReviewMetadata {
        ClassicCodeReviewMetadata {
            raw_bytes: self.prepared.raw_bytes as u32,
            digest: self.prepared.digest.clone(),
            skipped_chunks: self.prepared.skipped_chunks as u32,
            output_schema: CODE_REVIEW_SCHEMA.to_owned(),
            prompts: self
                .prepared
                .chunks
                .iter()
                .map(|chunk| chunk.prompt.clone())
                .collect(),
        }
    }

    /// Fail immediately on malformed/ungrounded output. Final assembly
    /// validates the same exact source and never reports a partial review.
    pub fn validate_chunk(&self, index: u32, reply: String) -> Result<(), ReadingDiffError> {
        self.prepared.compile_review_chunk(index as usize, &reply)?;
        Ok(())
    }

    pub fn finish(&self, replies: Vec<String>) -> Result<String, ReadingDiffError> {
        if replies.len() != self.prepared.chunks.len()
            || replies
                .iter()
                .any(|reply| reply.len() > MAX_REVIEW_REPLY_BYTES)
            || replies.iter().map(String::len).sum::<usize>() > MAX_REVIEW_REPLY_BYTES
        {
            return Err(ReadingDiffError {
                message: "Code Review replies are incomplete or exceed the total output budget."
                    .into(),
            });
        }
        let compiled = replies
            .iter()
            .enumerate()
            .map(|(index, reply)| self.prepared.compile_review_chunk(index, reply))
            .collect::<Result<Vec<_>, _>>()?;
        let result = self.prepared.finish_review(compiled)?;
        serde_json::to_string(&result).map_err(|_| ReadingDiffError {
            message: "Code Review result serialization failed.".into(),
        })
    }
}

impl From<reading_diff::ReadingDiffError> for ReadingDiffError {
    fn from(error: reading_diff::ReadingDiffError) -> Self {
        Self {
            message: error.message,
        }
    }
}

pub fn git_reading_diff_patch(
    path: String,
    file_path: Option<String>,
    old_path: Option<String>,
    area: Option<GitChangeArea>,
    commit_oid: Option<String>,
    parent_oid: Option<String>,
    base_ref: Option<String>,
) -> Result<Vec<u8>, GitError> {
    super::git::git_reading_diff_patch_internal(
        path, file_path, old_path, area, commit_oid, parent_oid, base_ref,
    )
}

pub fn prepare_reading_diff(
    diff: Vec<u8>,
    max_chunk_bytes: Option<u64>,
) -> Result<ReadingDiffPreparation, ReadingDiffError> {
    let max_chunk_bytes = max_chunk_bytes
        .map(usize::try_from)
        .transpose()
        .map_err(|_| ReadingDiffError {
            message: "The reading diff chunk limit exceeds this platform's capacity.".to_string(),
        })?;
    let prepared = reading_diff::prepare(&diff, max_chunk_bytes)?;
    Ok(ReadingDiffPreparation {
        raw_bytes: prepared.raw_bytes,
        schema_version: prepared.schema_version,
        rubric_version: prepared.rubric_version,
        plan_schema: reading_diff::plan_schema(),
        chunks: prepared
            .chunks
            .into_iter()
            .map(|chunk| ReadingDiffChunk {
                index: chunk.index,
                raw_diff: chunk.raw_diff,
                numbered_diff: chunk.numbered_diff,
                continuation_preamble: chunk.continuation_preamble,
            })
            .collect(),
    })
}

pub fn compile_reading_diff_plan(
    diff: Vec<u8>,
    source_diff: Vec<u8>,
    plan_json: String,
) -> Result<ReadingDiffCompileResult, ReadingDiffError> {
    reading_diff::compile_with_source(&diff, &source_diff, &plan_json)
        .map(ReadingDiffCompileResult::from)
        .map_err(Into::into)
}

pub fn merge_reading_diff_chunks(
    chunks: Vec<ReadingDiffCompiledChunk>,
    source_diff: Vec<u8>,
) -> Result<ReadingDiffCompileResult, ReadingDiffError> {
    let chunks = chunks
        .into_iter()
        .map(|chunk| reading_diff::CompiledChunk {
            index: chunk.index,
            continuation_preamble: chunk.continuation_preamble,
            result: reading_diff::CompileResult {
                reading_diff: chunk.reading_diff,
                summary: chunk.summary,
                changed_lines: chunk.changed_lines,
                retained_changed_lines: chunk.retained_changed_lines,
            },
        })
        .collect();
    reading_diff::merge_chunks(chunks, &source_diff)
        .map(ReadingDiffCompileResult::from)
        .map_err(Into::into)
}

impl From<reading_diff::CompileResult> for ReadingDiffCompileResult {
    fn from(result: reading_diff::CompileResult) -> Self {
        Self {
            reading_diff: result.reading_diff,
            summary: result.summary,
            changed_lines: result.changed_lines,
            retained_changed_lines: result.retained_changed_lines,
        }
    }
}
