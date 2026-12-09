//! Read-only local OOXML content search. No Office automation, ZIP extraction,
//! network access, macros, formula evaluation, or document writes.
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use roxmltree::{Document, Node, ParsingOptions};
use serde::{Deserialize, Serialize};
use zip::ZipArchive;

pub const SEARCH_FLAG: &str = "--native-document-search";
pub const MAX_QUERY_CHARS: usize = 256;
const MAX_HITS: usize = 300;
const MAX_XML_BYTES: u64 = 32 * 1024 * 1024;
const MAX_TOTAL_XML: u64 = 96 * 1024 * 1024;
const MAX_PACKAGE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 12_000;
const MAX_BLOCK_BYTES: usize = 1024 * 1024;
const MAX_NODES: u32 = 1_500_000;
const WORD_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const SHEET_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const STRICT_WORD: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";
const STRICT_SHEET: &str = "http://purl.oclc.org/ooxml/spreadsheetml/main";
const REL_ID: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const STRICT_REL_ID: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchError {
    UnsupportedFormat,
    InvalidQuery,
    InvalidSource,
    UntrustedSource,
    InvalidDocument,
    ResourceLimit,
    TimedOut,
    Canceled,
    WorkerUnavailable,
}
impl SearchError {
    pub fn message(self) -> &'static str {
        match self {
            Self::UnsupportedFormat => "Search is available for DOCX and XLSX documents.",
            Self::InvalidQuery => "Enter a search term (up to 256 characters).",
            Self::InvalidSource => "The document is missing, unreadable, or outside the workspace.",
            Self::UntrustedSource => "Search is blocked for an untrusted, protected, or non-local document.",
            Self::InvalidDocument => "This document is encrypted, damaged, or has an unsupported package structure.",
            Self::ResourceLimit => "Document search reached its safety limit. Open the document in Office to search the full content.",
            Self::TimedOut => "Document search timed out. Try again or open the document in Office.",
            Self::Canceled => "Document search canceled.",
            Self::WorkerUnavailable => "The document search worker is unavailable.",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchQuery {
    pub query: String,
    #[serde(default)]
    pub case_sensitive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHit {
    pub location: String,
    pub before: String,
    pub matched: String,
    pub after: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_context: Option<CellContext>,
}

/// Bounded read-only worksheet neighborhood; cached values, not Excel layout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellContext {
    pub sheet: String,
    pub first_row: u32,
    pub first_column: u32,
    pub selected_row: usize,
    pub selected_column: usize,
    pub hidden_sheet: bool,
    pub values: [String; 9],
}
const LAST_ROW: u32 = 1_048_576;
const LAST_COLUMN: u32 = 16_384;
const CONTEXT_VALUE_CHARS: usize = 24;

fn cell_coordinates(address: &str) -> Option<(u32,u32)> {
    let split = address.find(|c: char| !c.is_ascii_uppercase())?;
    let (letters, digits) = address.split_at(split);
    if letters.is_empty() || letters.len() > 3 || digits.is_empty()
        || digits.starts_with('0') || digits.len() > 7
        || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let column = letters.bytes().fold(0u32, |n, b| n * 26 + u32::from(b-b'A'+1));
    let row = digits.parse::<u32>().ok()?;
    (row > 0 && row <= LAST_ROW && column > 0 && column <= LAST_COLUMN).then_some((row,column))
}
impl CellContext {
    pub fn column_name(mut column: u32) -> String {
        if column == 0 || column > LAST_COLUMN { return String::new(); }
        let mut letters = Vec::new();
        while column != 0 {
            column -= 1;
            letters.push(b'A' + (column % 26) as u8);
            column /= 26;
        }
        letters.reverse();
        String::from_utf8(letters).unwrap_or_default()
    }
    fn new(name: &str, row: u32, column: u32, hidden_sheet: bool) -> Self {
        let first_row = row.saturating_sub(1).clamp(1,LAST_ROW-2);
        let first_column = column.saturating_sub(1).clamp(1,LAST_COLUMN-2);
        Self { sheet: name.into(), first_row, first_column,
            selected_row: (row-first_row) as usize, selected_column: (column-first_column) as usize,
            hidden_sheet, values: std::array::from_fn(|_| String::new()) }
    }
    pub fn valid_for(&self, location: &str) -> bool {
        self.first_row >= 1 && self.first_row <= LAST_ROW-2
            && self.first_column >= 1 && self.first_column <= LAST_COLUMN-2
            && self.selected_row < 3 && self.selected_column < 3
            && !self.sheet.is_empty() && self.sheet.chars().count() <= 31
            && self.values.iter().all(|v| v.chars().count() <= CONTEXT_VALUE_CHARS)
            && location == format!("{}!{}",self.sheet,self.selected_address())
    }
    pub fn selected_address(&self) -> String {
        format!("{}{}", Self::column_name(self.first_column+self.selected_column as u32),
            self.first_row+self.selected_row as u32)
    }
    /// Absolute, quoted Excel Go To reference for the verified selected cell.
    /// Never manufacture an external workbook reference from malformed names.
    pub fn excel_reference(&self) -> Option<String> {
        self.excel_reference_at(self.selected_row, self.selected_column)
    }
    /// Reference for any cell within the verified 3x3 context, including blanks.
    pub fn excel_reference_at(&self, row: usize, column: usize) -> Option<String> {
        if self.first_row == 0 || self.first_row > LAST_ROW-2
            || self.first_column == 0 || self.first_column > LAST_COLUMN-2
            || self.selected_row >= 3 || self.selected_column >= 3 || row >= 3 || column >= 3
            || self.sheet.is_empty() || self.sheet.chars().count() > 31
            || self.sheet.starts_with('\'') || self.sheet.ends_with('\'')
            || self.sheet.chars().any(|c| c.is_control() || "[]:*?/\\".contains(c)) {
            return None;
        }
        Some(format!("'{}'!${}${}", self.sheet.replace('\'', "''"),
            Self::column_name(self.first_column+column as u32),
            self.first_row+row as u32))
    }
    fn coordinates(&self) -> impl Iterator<Item=(u32,u32)> + '_ {
        (0..9).map(|i| (self.first_row+i/3,self.first_column+i%3))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchResult {
    pub total: usize,
    pub hits: Vec<SearchHit>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SearchResponse {
    pub result: Option<SearchResult>,
    pub error: Option<SearchError>,
}
impl From<Result<SearchResult, SearchError>> for SearchResponse {
    fn from(result: Result<SearchResult, SearchError>) -> Self {
        match result {
            Ok(result) => Self { result: Some(result), error: None },
            Err(error) => Self { result: None, error: Some(error) },
        }
    }
}

pub fn supports_search(path: &Path) -> bool {
    path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext|
        ext.eq_ignore_ascii_case("docx") || ext.eq_ignore_ascii_case("xlsx"))
}

struct Guard<'a> {
    cancel: &'a AtomicBool,
    deadline: Instant,
}
impl Guard<'_> {
    fn check(&self) -> Result<(), SearchError> {
        if self.cancel.load(Ordering::Relaxed) { Err(SearchError::Canceled) }
        else if Instant::now() >= self.deadline { Err(SearchError::TimedOut) }
        else { Ok(()) }
    }
}

struct Package<'a> {
    zip: ZipArchive<File>,
    remaining: u64,
    guard: &'a Guard<'a>,
}
impl<'a> Package<'a> {
    fn open(path: &Path, guard: &'a Guard<'a>) -> Result<Self, SearchError> {
        let file = File::open(path).map_err(|_| SearchError::InvalidSource)?;
        if file.metadata().map_err(|_| SearchError::InvalidSource)?.len() > MAX_PACKAGE_BYTES {
            return Err(SearchError::ResourceLimit);
        }
        guard.check()?;
        let zip = ZipArchive::new(file).map_err(|_| SearchError::InvalidDocument)?;
        if zip.len() > MAX_ENTRIES { return Err(SearchError::ResourceLimit); }
        Ok(Self { zip, remaining: MAX_TOTAL_XML, guard })
    }
    fn xml(&mut self, name: &str) -> Result<String, SearchError> {
        self.guard.check()?;
        let mut entry = self.zip.by_name(name).map_err(|_| SearchError::InvalidDocument)?;
        let limit = self.remaining.min(MAX_XML_BYTES);
        if entry.size() > limit { return Err(SearchError::ResourceLimit); }
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 32 * 1024];
        loop {
            self.guard.check()?;
            let read = entry.read(&mut chunk).map_err(|_| SearchError::InvalidDocument)?;
            if read == 0 { break; }
            if (bytes.len() as u64).saturating_add(read as u64) > limit {
                return Err(SearchError::ResourceLimit);
            }
            bytes.extend_from_slice(&chunk[..read]);
        }
        self.remaining -= bytes.len() as u64;
        if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
            let little = bytes[0] == 0xff;
            let rest = &bytes[2..];
            if rest.len() % 2 != 0 { return Err(SearchError::InvalidDocument); }
            let units: Vec<u16> = rest.chunks_exact(2).map(|pair| {
                let p = [pair[0], pair[1]];
                if little { u16::from_le_bytes(p) } else { u16::from_be_bytes(p) }
            }).collect();
            String::from_utf16(&units).map_err(|_| SearchError::InvalidDocument)
        } else {
            let start = if bytes.starts_with(&[0xef, 0xbb, 0xbf]) { 3 } else { 0 };
            String::from_utf8(if start == 0 { bytes } else { bytes.split_off(start) })
                .map_err(|_| SearchError::InvalidDocument)
        }
    }
}

fn parse(xml: &str) -> Result<Document<'_>, SearchError> {
    Document::parse_with_options(xml, ParsingOptions {
        allow_dtd: false, nodes_limit: MAX_NODES, ..ParsingOptions::default()
    }).map_err(|_| SearchError::InvalidDocument)
}

fn word(node: Node<'_, '_>, local: &str) -> bool {
    node.is_element() && node.tag_name().name() == local
        && matches!(node.tag_name().namespace(), Some(WORD_NS | STRICT_WORD))
}
fn sheet(node: Node<'_, '_>, local: &str) -> bool {
    node.is_element() && node.tag_name().name() == local
        && matches!(node.tag_name().namespace(), Some(SHEET_NS | STRICT_SHEET))
}
fn push_text(out: &mut String, text: &str) -> Result<(), SearchError> {
    if out.len().saturating_add(text.len()) > MAX_BLOCK_BYTES {
        return Err(SearchError::ResourceLimit);
    }
    out.push_str(text);
    Ok(())
}

/// Case-insensitive literal matching preserves offsets in the original text,
/// including Unicode lowercase expansions. No regex/backtracking execution.
struct Matcher<'a> {
    query: String,
    case_sensitive: bool,
    result: SearchResult,
    guard: &'a Guard<'a>,
}
impl<'a> Matcher<'a> {
    fn new(query: &SearchQuery, guard: &'a Guard<'a>) -> Result<Self, SearchError> {
        if query.query.trim().is_empty() || query.query.chars().count() > MAX_QUERY_CHARS
            || query.query.contains('\0') {
            return Err(SearchError::InvalidQuery);
        }
        let normalized = if query.case_sensitive { query.query.clone() }
            else { query.query.chars().flat_map(char::to_lowercase).collect() };
        Ok(Self { query: normalized, case_sensitive: query.case_sensitive,
            result: SearchResult { total: 0, hits: Vec::new() }, guard })
    }
    fn scan(&mut self, location: &str, text: &str) -> Result<(), SearchError> {
        self.guard.check()?;
        if text.is_empty() { return Ok(()); }
        if text.len() > MAX_BLOCK_BYTES { return Err(SearchError::ResourceLimit); }
        if self.case_sensitive {
            for (start, matched) in text.match_indices(&self.query) {
                self.result.total += 1;
                if self.result.hits.len() < MAX_HITS {
                    self.result.hits.push(make_hit(location, text, start, start + matched.len()));
                }
                if self.result.total % 256 == 0 { self.guard.check()?; }
            }
        } else {
            let mut folded = String::with_capacity(text.len());
            let mut boundaries = Vec::with_capacity(text.len().min(8192));
            for (original, ch) in text.char_indices() {
                boundaries.push((folded.len(), original));
                folded.extend(ch.to_lowercase());
            }
            boundaries.push((folded.len(), text.len()));
            for (start, matched) in folded.match_indices(&self.query) {
                let end = start + matched.len();
                let Ok(a) = boundaries.binary_search_by_key(&start, |p| p.0) else { continue };
                let Ok(b) = boundaries.binary_search_by_key(&end, |p| p.0) else { continue };
                self.result.total += 1;
                if self.result.hits.len() < MAX_HITS {
                    self.result.hits.push(make_hit(location, text, boundaries[a].1, boundaries[b].1));
                }
                if self.result.total % 256 == 0 { self.guard.check()?; }
            }
        }
        Ok(())
    }
}
fn make_hit(location: &str, text: &str, start: usize, end: usize) -> SearchHit {
    let mut before: String = text[..start].chars().rev().take(48).collect::<Vec<_>>()
        .into_iter().rev().collect();
    let mut after: String = text[end..].chars().take(48).collect();
    if before.len() < start { before.insert(0, '…'); }
    if after.len() < text.len() - end { after.push('…'); }
    SearchHit { location: location.chars().take(512).collect(), before,
        matched: text[start..end].to_owned(), after, cell_context: None }
}

/// Resolve internal OPC relationship targets, not Windows filesystem paths.
/// Never follow external links or attempt to retrieve a remote document.
fn target_part(source: &str, target: &str) -> Result<String, SearchError> {
    if target.is_empty() || target.contains(['\\', ':', '?', '#', '%', '\0']) {
        return Err(SearchError::InvalidDocument);
    }
    let mut parts: Vec<&str> = if target.starts_with('/') { Vec::new() }
        else { source.rsplit_once('/').map_or(Vec::new(), |(parent, _)| parent.split('/').collect()) };
    for piece in target.trim_start_matches('/').split('/') {
        match piece {
            "" | "." => {},
            ".." => { if parts.pop().is_none() { return Err(SearchError::InvalidDocument); } },
            piece => parts.push(piece),
        }
    }
    if parts.is_empty() { return Err(SearchError::InvalidDocument); }
    Ok(parts.join("/"))
}
fn relations_part(source: &str) -> String {
    source.rsplit_once('/').map_or_else(
        || format!("_rels/{source}.rels"),
        |(parent, file)| format!("{parent}/_rels/{file}.rels"),
    )
}

#[derive(Clone)]
struct Relation { kind: String, part: String }
fn relationships(pkg: &mut Package<'_>, source: &str) -> Result<HashMap<String, Relation>, SearchError> {
    let name = if source.is_empty() { "_rels/.rels".to_owned() } else { relations_part(source) };
    let xml = pkg.xml(&name)?;
    let doc = parse(&xml)?;
    let mut result = HashMap::new();
    for node in doc.root_element().children().filter(|node| node.is_element()) {
        if node.tag_name().name() != "Relationship" { continue; }
        if node.attribute("TargetMode").is_some_and(|value| !value.eq_ignore_ascii_case("Internal")) { continue; }
        let id = node.attribute("Id").ok_or(SearchError::InvalidDocument)?;
        let kind = node.attribute("Type").ok_or(SearchError::InvalidDocument)?;
        // Ignore unsupported relationship kinds (e.g. hyperlink, media).
        let kind = kind.rsplit('/').next().unwrap_or_default();
        if !matches!(kind, "officeDocument" | "worksheet" | "sharedStrings" | "header" | "footer" | "footnotes" | "endnotes") { continue; }
        let part = target_part(source, node.attribute("Target").ok_or(SearchError::InvalidDocument)?)?;
        if result.insert(id.to_owned(), Relation { kind: kind.to_owned(), part }).is_some() {
            return Err(SearchError::InvalidDocument);
        }
    }
    Ok(result)
}
fn office_part(pkg: &mut Package<'_>) -> Result<String, SearchError> {
    let rels = relationships(pkg, "")?;
    let mut parts = rels.values().filter(|r| r.kind == "officeDocument");
    let first = parts.next().ok_or(SearchError::InvalidDocument)?;
    if parts.next().is_some() { return Err(SearchError::InvalidDocument); }
    Ok(first.part.clone())
}

fn scan_word_part(pkg: &mut Package<'_>, matcher: &mut Matcher<'_>, part: &str, label: &str)
    -> Result<(), SearchError>
{
    let xml = pkg.xml(part)?;
    let doc = parse(&xml)?;
    let root = doc.root_element();
    if !matches!(root.tag_name().namespace(), Some(WORD_NS | STRICT_WORD)) {
        return Err(SearchError::InvalidDocument);
    }
    // Join runs within paragraphs (including tables). Nested text boxes have
    // their own paragraph, and must not duplicate the outer paragraph's text.
    for (index, para) in root.descendants().filter(|n| word(*n, "p")).enumerate() {
        matcher.guard.check()?;
        if para.ancestors().any(|n| word(n, "del")) { continue; }
        let mut value = String::new();
        for child in para.descendants().filter(|n| n.is_element()) {
            if child == para || child.ancestors().skip(1).find(|n| word(*n, "p")) != Some(para) {
                continue;
            }
            if child.ancestors().take_while(|n| *n != para).any(|n| word(n, "del")) { continue; }
            if word(child, "t") {
                push_text(&mut value, child.text().unwrap_or_default())?;
            } else if word(child, "tab") { push_text(&mut value, "\t")?; }
            else if word(child, "br") || word(child, "cr") { push_text(&mut value, "\n")?; }
        }
        matcher.scan(&format!("{label} · Paragraph {}", index + 1), &value)?;
    }
    Ok(())
}
fn scan_word(pkg: &mut Package<'_>, matcher: &mut Matcher<'_>) -> Result<(), SearchError> {
    let main = office_part(pkg)?;
    scan_word_part(pkg, matcher, &main, "Document")?;
    let rel_name = relations_part(&main);
    if pkg.zip.index_for_name(&rel_name).is_some() {
        let mut parts: Vec<_> = relationships(pkg, &main)?.into_values()
            .filter(|r| matches!(r.kind.as_str(), "header" | "footer" | "footnotes" | "endnotes")).collect();
        parts.sort_by(|a, b| a.part.cmp(&b.part));
        parts.dedup_by(|a, b| a.part == b.part);
        for relation in parts {
            let label = match relation.kind.as_str() {
                "header" => "Header", "footer" => "Footer", "footnotes" => "Footnotes", _ => "Endnotes",
            };
            scan_word_part(pkg, matcher, &relation.part, &format!("{label} ({})", relation.part))?;
        }
    }
    Ok(())
}

fn rich_text(node: Node<'_, '_>) -> Result<String, SearchError> {
    let mut result = String::new();
    for child in node.descendants().filter(|n| sheet(*n, "t")) {
        // Exclude phonetic guides: they are not the displayed cell value.
        if child.ancestors().any(|n| sheet(n, "rPh")) { continue; }
        push_text(&mut result, child.text().unwrap_or_default())?;
    }
    Ok(result)
}
fn cell_value<'a,'input>(cell: Node<'a,'input>, shared: &'a [String]) -> Result<Cow<'a,str>,SearchError> {
    let cached = cell.children().find(|n| sheet(*n, "v")).and_then(|n| n.text()).unwrap_or_default();
    match cell.attribute("t") {
        Some("s") => {
            let index = cached.parse::<usize>().map_err(|_| SearchError::InvalidDocument)?;
            Ok(Cow::Borrowed(shared.get(index).ok_or(SearchError::InvalidDocument)?.as_str()))
        }
        Some("inlineStr") => Ok(Cow::Owned(rich_text(cell)?)),
        _ => Ok(Cow::Borrowed(cached)),
    }
}
fn short_cell_value(value: &str) -> String {
    let mut chars = value.chars();
    let mut short: String = chars.by_ref().take(CONTEXT_VALUE_CHARS-1).collect();
    if let Some(last) = chars.next() {
        if chars.next().is_some() { short.push('…'); }
        else { short.push(last); }
    }
    short
}

/// Only retained matches' neighbors (at most 2,700 coordinates).
/// No dense sheet allocation, no repeat parsing, no formulas evaluated.
fn attach_cell_contexts(root: Node<'_, '_>, shared: &[String], name: &str,
    hidden_sheet: bool, hits: &mut [SearchHit], guard: &Guard<'_>) -> Result<(),SearchError>
{
    if hits.is_empty() || name.is_empty() || name.chars().count() > 31 { return Ok(()); }
    let prefix = format!("{name}!");
    let contexts: Vec<_> = hits.iter().map(|hit| {
        let (row,col) = cell_coordinates(hit.location.strip_prefix(&prefix)?)?;
        Some(CellContext::new(name,row,col,hidden_sheet))
    }).collect();
    let wanted: HashSet<_> = contexts.iter().flatten().flat_map(CellContext::coordinates).collect();
    if wanted.is_empty() { return Ok(()); }
    let mut values = HashMap::with_capacity(wanted.len());
    let mut duplicate = HashSet::new();
    for cell in root.descendants().filter(|n| sheet(*n,"c")) {
        guard.check()?;
        let Some(coord) = cell.attribute("r").and_then(cell_coordinates) else { continue; };
        if !wanted.contains(&coord) { continue; }
        if values.insert(coord, short_cell_value(&cell_value(cell,shared)?)).is_some() {
            duplicate.insert(coord);
        }
    }
    for (hit,context) in hits.iter_mut().zip(contexts) {
        let Some(mut context) = context else { continue; };
        let coords: Vec<_> = context.coordinates().collect();
        if coords.iter().any(|p| duplicate.contains(p)) ||
            !values.contains_key(&coords[context.selected_row*3+context.selected_column]) {
            continue;
        }
        for (i,coord) in coords.iter().enumerate() {
            if let Some(value) = values.get(coord) { context.values[i] = value.clone(); }
        }
        if context.valid_for(&hit.location) { hit.cell_context = Some(context); }
    }
    Ok(())
}
fn scan_excel(pkg: &mut Package<'_>, matcher: &mut Matcher<'_>) -> Result<(), SearchError> {
    let workbook = office_part(pkg)?;
    let xml = pkg.xml(&workbook)?;
    let book = parse(&xml)?;
    if !sheet(book.root_element(), "workbook") { return Err(SearchError::InvalidDocument); }
    let rels = relationships(pkg, &workbook)?;
    let shared = if let Some(rel) = rels.values().find(|r| r.kind == "sharedStrings") {
        let xml = pkg.xml(&rel.part)?;
        let doc = parse(&xml)?;
        if !sheet(doc.root_element(), "sst") { return Err(SearchError::InvalidDocument); }
        let mut strings = Vec::new();
        for item in doc.root_element().children().filter(|n| sheet(*n, "si")) {
            matcher.guard.check()?;
            strings.push(rich_text(item)?);
        }
        strings
    } else { Vec::new() };
    for tab in book.descendants().filter(|n| sheet(*n, "sheet")) {
        matcher.guard.check()?;
        let name = tab.attribute("name").ok_or(SearchError::InvalidDocument)?;
        let id = tab.attribute((REL_ID, "id")).or_else(|| tab.attribute((STRICT_REL_ID, "id")))
            .ok_or(SearchError::InvalidDocument)?;
        // Chart sheets etc. are not worksheet cells.
        let Some(rel) = rels.get(id).filter(|r| r.kind == "worksheet") else { continue; };
        let xml = pkg.xml(&rel.part)?;
        let doc = parse(&xml)?;
        if !sheet(doc.root_element(), "worksheet") { return Err(SearchError::InvalidDocument); }
        let first_hit = matcher.result.hits.len();
        for (index, cell) in doc.descendants().filter(|n| sheet(*n, "c")).enumerate() {
            matcher.guard.check()?;
            let address = cell.attribute("r").map(str::to_owned)
                .unwrap_or_else(|| format!("Cell {}", index + 1));
            let value = cell_value(cell,&shared)?;
            matcher.scan(&format!("{name}!{address}"), &value)?;
        }
        let hidden_sheet = tab.attribute("state").is_some_and(|s| s != "visible");
        attach_cell_contexts(doc.root_element(),&shared,name,hidden_sheet,
            &mut matcher.result.hits[first_hit..],matcher.guard)?;
    }
    Ok(())
}

/// On Windows enforce the same trusted local source rules as native preview.
/// Search is deliberately independent of the Office handler's COM apartment.
#[cfg(windows)]
pub fn search_document(root: &Path, path: &Path, query: &SearchQuery, cancel: &AtomicBool)
    -> Result<SearchResult, SearchError>
{
    if !supports_search(path) { return Err(SearchError::UnsupportedFormat); }
    let resolved = crate::win::trusted_source(root, path).map_err(|reason| match reason {
        crate::Unavailable::UntrustedSource => SearchError::UntrustedSource,
        _ => SearchError::InvalidSource,
    })?;
    let guard = Guard { cancel, deadline: Instant::now() + Duration::from_secs(45) };
    let mut matcher = Matcher::new(query, &guard)?;
    let mut pkg = Package::open(&resolved, &guard)?;
    if path.extension().unwrap().eq_ignore_ascii_case("docx") {
        scan_word(&mut pkg, &mut matcher)?;
    } else { scan_excel(&mut pkg, &mut matcher)?; }
    guard.check()?;
    Ok(matcher.result)
}

/// A small JSON request on stdin, a bounded JSON reply on stdout. The
/// executable is the already installed preview helper, not a shell command.
#[cfg(windows)]
pub fn run_worker(args: &[std::ffi::OsString]) -> i32 {
    if args.len() != 2 { return 2; }
    let root = PathBuf::from(&args[0]);
    let path = PathBuf::from(&args[1]);
    if !root.is_absolute() { return 2; }
    let mut bytes = Vec::new();
    let result = if std::io::stdin().take(4097).read_to_end(&mut bytes).is_ok() && bytes.len() <= 4096 {
        match serde_json::from_slice::<SearchQuery>(&bytes) {
            Ok(query) => search_document(&root, &path, &query, &AtomicBool::new(false)),
            Err(_) => Err(SearchError::InvalidQuery),
        }
    } else { Err(SearchError::InvalidQuery) };
    let response = SearchResponse::from(result);
    let mut stdout = std::io::stdout().lock();
    if serde_json::to_writer(&mut stdout, &response).is_err() || stdout.flush().is_err() { 1 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cell_context_bounds_and_address_roundtrip() {
        for address in ["A1","B200","AA900","XFD1048576"] {
            let (row,column) = cell_coordinates(address).unwrap();
            let c = CellContext::new("Sales!2026",row,column,true);
            assert!(c.valid_for(&format!("Sales!2026!{address}")));
            assert_eq!(c.selected_address(),address);
            assert_eq!(c.coordinates().count(),9);
        }
        for address in ["","A0","A01","A1048577","XFE1","a1","A1:B2","$A$1","A1\n"] {
            assert!(cell_coordinates(address).is_none());
        }
        assert_eq!(short_cell_value(&"中".repeat(25)).chars().count(),24);
        assert_eq!(short_cell_value(&"中".repeat(24)),"中".repeat(24));
    }
    #[test]
    fn excel_reference_quotes_sheet_names_and_bounds() {
        let context = CellContext::new("O'Brien ! 2026", LAST_ROW, LAST_COLUMN, true);
        assert_eq!(context.excel_reference().as_deref(), Some("'O''Brien ! 2026'!$XFD$1048576"));
        assert_eq!(CellContext::new("營收",1,1,false).excel_reference().as_deref(), Some("'營收'!$A$1"));
        for name in ["[external]Sheet", "Bad:Sheet", "Bad\nSheet", "'Bad", "Bad'"] {
            assert!(CellContext::new(name,1,1,false).excel_reference().is_none());
        }
        assert_eq!(context.excel_reference_at(0,0).as_deref(), Some("'O''Brien ! 2026'!$XFB$1048574"));
        assert_eq!(context.excel_reference_at(2,2), context.excel_reference());
        assert!(context.excel_reference_at(3,0).is_none());
        assert!(context.excel_reference_at(0,usize::MAX).is_none());
        let mut invalid = context;
        invalid.selected_row = usize::MAX;
        assert!(invalid.excel_reference().is_none());
        assert!(invalid.excel_reference_at(0,0).is_none());
    }
    #[test]
    fn cell_context_rejects_duplicate_coordinates_and_keeps_blank_neighbors() {
        let cancel = AtomicBool::new(false);
        let guard = Guard { cancel:&cancel, deadline:Instant::now()+Duration::from_secs(1) };
        let xml = format!(r#"<worksheet xmlns="{SHEET_NS}"><sheetData><row>
          <c r="B2" t="inlineStr"><is><t>target</t></is></c><c r="C2"><v>42</v></c>
          <c r="Z9"><v>7</v></c><c r="Z9"><v>8</v></c>
          </row></sheetData></worksheet>"#);
        let doc = parse(&xml).unwrap();
        let mut hits = vec![make_hit("Sheet!B2","target",0,6),make_hit("Sheet!Z9","7",0,1)];
        attach_cell_contexts(doc.root_element(),&[],"Sheet",false,&mut hits,&guard).unwrap();
        let c = hits[0].cell_context.as_ref().unwrap();
        assert_eq!(c.values[4],"target");
        assert_eq!(c.values[5],"42");
        assert_eq!(c.values[0],"");
        assert!(hits[1].cell_context.is_none());
    }
    #[test]
    fn maximum_context_reply_fits_existing_wire_budget() {
        let name = "中".repeat(31);
        let mut hit = SearchHit { location: format!("{name}!XFD1048576"), before: "\u{1}".repeat(49),
            matched: "\u{1}".repeat(256), after: "\u{1}".repeat(49),
            cell_context: Some(CellContext::new(&name,LAST_ROW,LAST_COLUMN,false)) };
        hit.cell_context.as_mut().unwrap().values = std::array::from_fn(|_| "\u{1}".repeat(24));
        let response = SearchResponse::from(Ok(SearchResult { total:MAX_HITS,hits:vec![hit;MAX_HITS] }));
        assert!(serde_json::to_vec(&response).unwrap().len() < 2*1024*1024);
    }
    #[test]
    fn literal_unicode_and_original_offsets() {
        let cancel = AtomicBool::new(false);
        let guard = Guard { cancel: &cancel, deadline: Instant::now() + Duration::from_secs(1) };
        let mut m = Matcher::new(&SearchQuery { query: "a中".into(), case_sensitive: false }, &guard).unwrap();
        m.scan("Paragraph 1", "😀A中文 a中文").unwrap();
        assert_eq!(m.result.total, 2);
        assert_eq!(m.result.hits[0].matched, "A中");
        assert_eq!(m.result.hits[0].before, "😀");
        assert_eq!(m.result.hits[1].matched, "a中");
    }
    #[test]
    fn bounded_results_count_all_occurrences() {
        let cancel = AtomicBool::new(false);
        let guard = Guard { cancel: &cancel, deadline: Instant::now() + Duration::from_secs(1) };
        let mut m = Matcher::new(&SearchQuery { query: "x".into(), case_sensitive: true }, &guard).unwrap();
        m.scan("p", &"xX".repeat(500)).unwrap();
        assert_eq!(m.result.total, 500);
        assert_eq!(m.result.hits.len(), MAX_HITS);
        cancel.store(true, Ordering::Relaxed);
        assert_eq!(m.scan("p", "x"), Err(SearchError::Canceled));
    }
    #[test]
    fn package_paths_do_not_escape_or_follow_links() {
        assert_eq!(target_part("xl/workbook.xml", "worksheets/sheet2.xml").unwrap(), "xl/worksheets/sheet2.xml");
        assert_eq!(target_part("xl/workbook.xml", "/custom/sheet.xml").unwrap(), "custom/sheet.xml");
        for target in ["../../secret", "https://example.com", "C:\\secret", "%2e%2e/file"] {
            assert!(target_part("xl/workbook.xml", target).is_err());
        }
    }
    #[test]
    fn xml_dtd_is_not_allowed() {
        assert!(parse("<!DOCTYPE x [<!ENTITY s SYSTEM 'file:///secret'>]><x>&s;</x>").is_err());
    }
}
