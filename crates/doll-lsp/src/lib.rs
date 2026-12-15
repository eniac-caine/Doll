//! The Doll language server, started by `doll lsp`. Editors such as VS Code talk to it
//! over standard input and output with the Language Server Protocol.
//!
//! It checks each open file the way `doll check` does, as the user types, and offers:
//! problems underlined where they are, what a name is on hover, completion of names,
//! keywords and library formulas, going to where a name was defined, and `doll fmt`.

use doll_load::{Files, Loaded, PackageRoot, Packages, normalise};
use doll_syntax::Keyword;
use doll_syntax::library::{CORE_FUNCTIONS, MODULES};
use lsp_server::{Connection, Message, Notification, Request, RequestId, Response};
use lsp_types::notification::{
    DidChangeTextDocument, DidCloseTextDocument, DidOpenTextDocument, DidSaveTextDocument,
    Notification as _, PublishDiagnostics,
};
use lsp_types::request::{
    Completion, Formatting, GotoDefinition, HoverRequest, Request as _, Shutdown,
};
use lsp_types::{
    CompletionItem, CompletionItemKind, CompletionOptions, CompletionResponse, Diagnostic,
    DiagnosticSeverity, DidChangeTextDocumentParams, DidCloseTextDocumentParams,
    DidOpenTextDocumentParams, DocumentFormattingParams, GotoDefinitionParams,
    GotoDefinitionResponse, Hover, HoverContents, HoverParams, HoverProviderCapability, Location,
    MarkupContent, MarkupKind, OneOf, Position, PublishDiagnosticsParams, Range,
    ServerCapabilities, TextDocumentSyncCapability, TextDocumentSyncKind, TextEdit, Url,
};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

/// Runs the server on standard input and output until the editor says goodbye.
pub fn run() -> Result<(), String> {
    let (connection, threads) = Connection::stdio();
    serve(&connection)?;
    drop(connection);
    threads.join().map_err(|e| e.to_string())
}

/// What the server can do, as told to the editor.
/// Words of phrases that aren't reserved, offered with what they do.
const PHRASES: &[(&str, &str)] = &[
    (
        "where",
        "keeps the items for which a condition is yes: `sales where amount > 100 USD`",
    ),
    (
        "sorted",
        "puts a list in order: `sales sorted by amount descending`",
    ),
    (
        "grouped",
        "splits a list into groups: `sales grouped by region`",
    ),
    (
        "keyed",
        "makes a lookup from a list: `accounts keyed by id`",
    ),
    (
        "lookup",
        "values found by their keys: `lookup { \"EUR\" to 1.08; }`, `lookup \"EUR\" in rates`",
    ),
    ("keys", "the keys of a lookup: `keys of rates`"),
    ("values", "the values of a lookup: `values of rates`"),
    (
        "until",
        "a loop with a limit: `repeat at most 100 times until change < 0.001 { … }`",
    ),
    (
        "strategy",
        "decides with `buy` and `sell`: `strategy name(bars as list of Bar, position as Position) { … }`",
    ),
    (
        "buy",
        "an order in a strategy: `buy 10;` or `buy 10 at 182.40 USD;`",
    ),
    (
        "sell",
        "an order in a strategy: `sell 10;` or `sell 10 at 182.40 USD;`",
    ),
    (
        "limit",
        "a risk limit at the top of a strategy: `limit position to 100;`, `limit order to 20;`, `limit loss to 5_000 USD;`",
    ),
    (
        "backtest",
        "runs a strategy over past bars: `backtest s over bars for es starting with 100_000 USD`",
    ),
    ("descending", "largest first, after `sorted by`"),
    ("then", "a second sort key: `sorted by region then amount`"),
    ("first", "the first item, or missing: `first of sales`"),
    ("last", "the last item, or missing: `last of sales`"),
    (
        "it",
        "each item, inside `where`, `sorted by`, `grouped by` and `each`",
    ),
    (
        "write",
        "writes a list to a CSV, Excel or SQLite file: `write sales to \"out.csv\";`",
    ),
    (
        "chart",
        "draws lists as an SVG picture: `chart line of prices against days titled \"Prices\" to \"prices.svg\";` (or `bars`, `points`)",
    ),
];

fn capabilities() -> ServerCapabilities {
    ServerCapabilities {
        text_document_sync: Some(TextDocumentSyncCapability::Kind(TextDocumentSyncKind::FULL)),
        hover_provider: Some(HoverProviderCapability::Simple(true)),
        completion_provider: Some(CompletionOptions::default()),
        definition_provider: Some(OneOf::Left(true)),
        document_formatting_provider: Some(OneOf::Left(true)),
        ..Default::default()
    }
}

/// Serves one editor on `connection`: the handshake, then messages until shutdown.
pub fn serve(connection: &Connection) -> Result<(), String> {
    let caps = serde_json::to_value(capabilities()).map_err(|e| e.to_string())?;
    let (id, _params) = connection.initialize_start().map_err(|e| e.to_string())?;
    connection
        .initialize_finish(
            id,
            serde_json::json!({
                "capabilities": caps,
                "serverInfo": { "name": "doll", "version": env!("CARGO_PKG_VERSION") },
            }),
        )
        .map_err(|e| e.to_string())?;
    let mut server = Server::default();
    for message in &connection.receiver {
        match message {
            Message::Request(request) => {
                if connection
                    .handle_shutdown(&request)
                    .map_err(|e| e.to_string())?
                {
                    return Ok(());
                }
                let response = server.request(request);
                send(connection, Message::Response(response))?;
            }
            Message::Notification(note) => {
                for out in server.notification(note) {
                    send(connection, Message::Notification(out))?;
                }
            }
            Message::Response(_) => {}
        }
    }
    Ok(())
}

fn send(connection: &Connection, message: Message) -> Result<(), String> {
    connection.sender.send(message).map_err(|e| e.to_string())
}

/// A name in a checked file: where it is, what it is, and where it was defined.
#[derive(Clone)]
struct Known {
    /// Local byte range in the file.
    start: usize,
    end: usize,
    description: String,
    defined_at: Option<Location>,
    /// Whether this is the place the name is defined.
    defines: bool,
}

/// What the server knows about one open file from its last check.
#[derive(Default, Clone)]
struct Analysis {
    names: Vec<Known>,
}

#[derive(Default)]
struct Server {
    /// Open files: their text as the editor has it.
    open: HashMap<Url, String>,
    /// The last check of each open file. Kept while a file has grammar problems, so
    /// hover and completion still work while typing.
    analyses: HashMap<Url, Analysis>,
    /// For each open file, the other files it reported problems in last time.
    reported: HashMap<Url, HashSet<Url>>,
    /// The packages of each package folder, worked out once.
    packages: HashMap<PathBuf, Packages>,
}

/// Files as the editor has them, or else as they are on disk.
struct Overlay<'a> {
    open: HashMap<String, &'a str>,
}

impl Files for Overlay<'_> {
    fn read(&self, path: &str) -> io::Result<String> {
        match self.open.get(&normalise(path)) {
            Some(text) => Ok(text.to_string()),
            None => std::fs::read_to_string(path),
        }
    }
}

impl Server {
    fn request(&mut self, request: Request) -> Response {
        let id = request.id.clone();
        let result = match request.method.as_str() {
            HoverRequest::METHOD => parse::<HoverParams>(request)
                .map(|p| serde_json::to_value(self.hover(&p)).unwrap_or_default()),
            GotoDefinition::METHOD => parse::<GotoDefinitionParams>(request)
                .map(|p| serde_json::to_value(self.definition(&p)).unwrap_or_default()),
            Completion::METHOD => parse::<lsp_types::CompletionParams>(request)
                .map(|p| serde_json::to_value(self.completion(&p)).unwrap_or_default()),
            Formatting::METHOD => parse::<DocumentFormattingParams>(request)
                .map(|p| serde_json::to_value(self.format(&p)).unwrap_or_default()),
            Shutdown::METHOD => Ok(serde_json::Value::Null),
            other => {
                return Response::new_err(
                    id,
                    lsp_server::ErrorCode::MethodNotFound as i32,
                    format!("doll lsp doesn't do {other}"),
                );
            }
        };
        match result {
            Ok(value) => Response::new_ok(id, value),
            Err(e) => error_response(id, e),
        }
    }

    fn notification(&mut self, note: Notification) -> Vec<Notification> {
        match note.method.as_str() {
            DidOpenTextDocument::METHOD => {
                if let Ok(p) = serde_json::from_value::<DidOpenTextDocumentParams>(note.params) {
                    self.open.insert(p.text_document.uri, p.text_document.text);
                }
            }
            DidChangeTextDocument::METHOD => {
                if let Ok(p) = serde_json::from_value::<DidChangeTextDocumentParams>(note.params)
                    && let Some(change) = p.content_changes.into_iter().last()
                {
                    self.open.insert(p.text_document.uri, change.text);
                }
            }
            DidCloseTextDocument::METHOD => {
                if let Ok(p) = serde_json::from_value::<DidCloseTextDocumentParams>(note.params) {
                    let uri = p.text_document.uri;
                    self.open.remove(&uri);
                    self.analyses.remove(&uri);
                    let mut out = vec![publish(&uri, Vec::new())];
                    for other in self.reported.remove(&uri).unwrap_or_default() {
                        out.push(publish(&other, Vec::new()));
                    }
                    return out;
                }
            }
            DidSaveTextDocument::METHOD => {
                // doll.toml may have changed: work packages out again.
                self.packages.clear();
            }
            _ => return Vec::new(),
        }
        // One file can use another, so check every open file again.
        let uris: Vec<Url> = self.open.keys().cloned().collect();
        uris.iter().flat_map(|uri| self.check(uri)).collect()
    }

    /// Checks an open file and returns the problems to show.
    fn check(&mut self, uri: &Url) -> Vec<Notification> {
        let Some(main) = file_path(uri) else {
            return Vec::new();
        };
        let packages = self.packages_for(Path::new(&main));
        let overlay = Overlay {
            open: self
                .open
                .iter()
                .filter_map(|(u, t)| Some((file_path(u)?, t.as_str())))
                .collect(),
        };
        let Ok(loaded) = doll_load::load_with(&main, &overlay, &packages) else {
            return Vec::new();
        };
        let (problems, facts) = loaded.check_with_facts();

        let mut by_file: HashMap<Url, Vec<Diagnostic>> = HashMap::new();
        by_file.insert(uri.clone(), Vec::new());
        for d in &problems {
            let Some((file, start)) = loaded.map.locate(d.span.start) else {
                continue;
            };
            let Some(file_uri) = self.url_for(file) else {
                continue;
            };
            let text = file_text(&loaded, start);
            let range = range(text, d.span.start - start, d.span.end.saturating_sub(start));
            let message = match &d.help {
                Some(help) => format!("{}\nTry: {help}", d.message),
                None => d.message.clone(),
            };
            by_file.entry(file_uri).or_default().push(Diagnostic {
                range,
                severity: Some(DiagnosticSeverity::ERROR),
                source: Some("doll".into()),
                message,
                ..Default::default()
            });
        }

        // What each name in this file is, unless the file can't be checked right now.
        if loaded.problems.is_empty() {
            let mut names = Vec::new();
            for f in &facts {
                let Some((file, start)) = loaded.map.locate(f.span.start) else {
                    continue;
                };
                if !same_path(file, &main) {
                    continue;
                }
                let defined_at = f.defined_at.and_then(|d| {
                    let (dfile, dstart) = loaded.map.locate(d.start)?;
                    let text = file_text(&loaded, dstart);
                    Some(Location {
                        uri: self.url_for(dfile)?,
                        range: range(text, d.start - dstart, d.end - dstart),
                    })
                });
                names.push(Known {
                    start: f.span.start - start,
                    end: f.span.end - start,
                    description: f.description.clone(),
                    defined_at,
                    defines: f.defined_at == Some(f.span),
                });
            }
            self.analyses.insert(uri.clone(), Analysis { names });
        }

        // Files that had problems last time and have none now are cleared.
        let now: HashSet<Url> = by_file.keys().filter(|u| *u != uri).cloned().collect();
        let before = self
            .reported
            .insert(uri.clone(), now.clone())
            .unwrap_or_default();
        let mut out: Vec<Notification> = before
            .difference(&now)
            .filter(|u| !self.open.contains_key(*u))
            .map(|u| publish(u, Vec::new()))
            .collect();
        for (file_uri, diagnostics) in by_file {
            // Another open file reports its own problems.
            if file_uri != *uri && self.open.contains_key(&file_uri) {
                continue;
            }
            out.push(publish(&file_uri, diagnostics));
        }
        out
    }

    /// The address of a file: the one the editor uses if it is open, so problems land
    /// on the right tab (VS Code on Windows writes `c%3A` where Doll has `C:`).
    fn url_for(&self, path: &str) -> Option<Url> {
        self.open
            .keys()
            .find(|u| file_path(u).is_some_and(|p| same_path(&p, path)))
            .cloned()
            .or_else(|| file_url(path))
    }

    /// The packages a file can use, if it is inside a package.
    fn packages_for(&mut self, file: &Path) -> Packages {
        let Some(root) = file.parent().and_then(doll_pkg::find_root) else {
            return Packages::default();
        };
        if let Some(p) = self.packages.get(&root) {
            return p.clone();
        }
        let packages = match doll_pkg::resolve(&root, false) {
            Ok(resolved) => Packages {
                roots: resolved
                    .packages
                    .iter()
                    .map(|p| PackageRoot {
                        dir: normalise(&p.dir.to_string_lossy()),
                        deps: p
                            .dependencies
                            .iter()
                            .map(|(name, dir)| (name.clone(), normalise(&dir.to_string_lossy())))
                            .collect(),
                    })
                    .collect(),
            },
            Err(_) => Packages::default(),
        };
        self.packages.insert(root, packages.clone());
        packages
    }

    /// The name under the cursor, the smallest one if several overlap.
    fn known_at(&self, uri: &Url, position: Position) -> Option<&Known> {
        let text = self.open.get(uri)?;
        let offset = offset(text, position);
        self.analyses
            .get(uri)?
            .names
            .iter()
            .filter(|k| k.start <= offset && offset <= k.end)
            .min_by_key(|k| k.end - k.start)
    }

    fn hover(&self, p: &HoverParams) -> Option<Hover> {
        let uri = &p.text_document_position_params.text_document.uri;
        let position = p.text_document_position_params.position;
        let text = self.open.get(uri)?;
        let value = match self.known_at(uri, position) {
            Some(k) => {
                let name = &text[k.start..k.end];
                format!("`{name}`: {}", k.description)
            }
            None => {
                let word = word_at(text, offset(text, position))?;
                library_description(word)?
            }
        };
        Some(Hover {
            contents: HoverContents::Markup(MarkupContent {
                kind: MarkupKind::Markdown,
                value,
            }),
            range: None,
        })
    }

    fn definition(&self, p: &GotoDefinitionParams) -> Option<GotoDefinitionResponse> {
        let uri = &p.text_document_position_params.text_document.uri;
        let k = self.known_at(uri, p.text_document_position_params.position)?;
        k.defined_at.clone().map(GotoDefinitionResponse::Scalar)
    }

    fn completion(&self, p: &lsp_types::CompletionParams) -> Option<CompletionResponse> {
        let uri = &p.text_document_position.text_document.uri;
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        if let (Some(text), Some(analysis)) = (self.open.get(uri), self.analyses.get(uri)) {
            for k in analysis.names.iter().filter(|k| k.defines) {
                let Some(name) = text.get(k.start..k.end) else {
                    continue;
                };
                if !seen.insert(name.to_string()) {
                    continue;
                }
                let kind = if k.description.starts_with("formula") {
                    CompletionItemKind::FUNCTION
                } else if k.description.starts_with("record") || k.description.starts_with("choice")
                {
                    CompletionItemKind::STRUCT
                } else {
                    CompletionItemKind::VARIABLE
                };
                items.push(item(name, kind, &k.description));
            }
        }
        for k in Keyword::ALL {
            items.push(item(k.as_str(), CompletionItemKind::KEYWORD, "keyword"));
        }
        for (word, what) in PHRASES {
            items.push(item(word, CompletionItemKind::KEYWORD, what));
        }
        for f in CORE_FUNCTIONS {
            items.push(item(f, CompletionItemKind::FUNCTION, "built-in formula"));
        }
        for m in MODULES {
            items.push(item(
                m.name,
                CompletionItemKind::MODULE,
                "standard library module",
            ));
            for (f, _) in m.functions {
                if seen.insert(format!("{}.{f}", m.name)) {
                    items.push(item(
                        f,
                        CompletionItemKind::FUNCTION,
                        &format!("from module `{}`: needs `use {};`", m.name, m.name),
                    ));
                }
            }
        }
        Some(CompletionResponse::Array(items))
    }

    fn format(&self, p: &DocumentFormattingParams) -> Option<Vec<TextEdit>> {
        let text = self.open.get(&p.text_document.uri)?;
        let neat = doll_syntax::format::format(text).ok()?;
        if neat == *text {
            return Some(Vec::new());
        }
        Some(vec![TextEdit {
            range: range(text, 0, text.len()),
            new_text: neat,
        }])
    }
}

fn parse<P: serde::de::DeserializeOwned>(request: Request) -> Result<P, String> {
    serde_json::from_value(request.params).map_err(|e| e.to_string())
}

fn error_response(id: RequestId, message: String) -> Response {
    Response::new_err(id, lsp_server::ErrorCode::InvalidParams as i32, message)
}

fn publish(uri: &Url, diagnostics: Vec<Diagnostic>) -> Notification {
    Notification::new(
        PublishDiagnostics::METHOD.to_string(),
        PublishDiagnosticsParams {
            uri: uri.clone(),
            diagnostics,
            version: None,
        },
    )
}

fn item(label: &str, kind: CompletionItemKind, detail: &str) -> CompletionItem {
    CompletionItem {
        label: label.to_string(),
        kind: Some(kind),
        detail: Some(detail.to_string()),
        ..Default::default()
    }
}

/// What a standard library word is, for hover where the checker has nothing.
fn library_description(word: &str) -> Option<String> {
    if CORE_FUNCTIONS.contains(&word) {
        return Some(format!("`{word}`: a built-in formula"));
    }
    if let Some(m) = MODULES.iter().find(|m| m.name == word) {
        return Some(format!(
            "`{word}`: a standard library module, with {} formulas. Bring it in with `use {word};`.",
            m.functions.len()
        ));
    }
    let modules: Vec<String> = MODULES
        .iter()
        .filter(|m| m.functions.iter().any(|(f, _)| *f == word))
        .map(|m| format!("`{}`", m.name))
        .collect();
    if !modules.is_empty() {
        return Some(format!(
            "`{word}`: a formula from module {}",
            modules.join(" or ")
        ));
    }
    Keyword::from_word(word).map(|_| format!("`{word}`: a Doll keyword"))
}

/// The path of a `file:` URL, normalised as the loader writes paths.
fn file_path(uri: &Url) -> Option<String> {
    let path = uri.to_file_path().ok()?;
    Some(normalise(&path.to_string_lossy()))
}

/// Whether two paths are the same file. Windows ignores the case of letters.
fn same_path(a: &str, b: &str) -> bool {
    let (a, b) = (normalise(a), normalise(b));
    if cfg!(windows) {
        a.eq_ignore_ascii_case(&b)
    } else {
        a == b
    }
}

fn file_url(path: &str) -> Option<Url> {
    Url::from_file_path(Path::new(path)).ok()
}

/// The text of the file starting at `start` in the loaded program's joined text.
fn file_text(loaded: &Loaded, start: usize) -> &str {
    let text = &loaded.map.text[start..];
    let end = loaded
        .map
        .starts()
        .into_iter()
        .find(|s| *s > start)
        .map_or(text.len(), |s| (s - start).saturating_sub(1));
    &text[..end.min(text.len())]
}

/// The word (a name or keyword) around a byte offset.
fn word_at(text: &str, at: usize) -> Option<&str> {
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let at = at.min(text.len());
    let start = text[..at]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(at, |(i, _)| i);
    let end = text[at..]
        .char_indices()
        .find(|(_, c)| !is_word(*c))
        .map_or(text.len(), |(i, _)| at + i);
    (start < end).then(|| &text[start..end])
}

/// An editor position (line, and UTF-16 units along it) as a byte offset in `text`.
pub fn offset(text: &str, position: Position) -> usize {
    let mut line_start = 0;
    for _ in 0..position.line {
        match text[line_start..].find('\n') {
            Some(i) => line_start += i + 1,
            None => return text.len(),
        }
    }
    let line_end = text[line_start..]
        .find('\n')
        .map_or(text.len(), |i| line_start + i);
    let mut units = 0;
    for (i, c) in text[line_start..line_end].char_indices() {
        if units >= position.character as usize {
            return line_start + i;
        }
        units += c.len_utf16();
    }
    line_end
}

/// A byte offset in `text` as an editor position.
pub fn position(text: &str, offset: usize) -> Position {
    let offset = offset.min(text.len());
    let before = &text[..offset];
    let line = before.matches('\n').count();
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let character: usize = before[line_start..].chars().map(char::len_utf16).sum();
    Position::new(line as u32, character as u32)
}

fn range(text: &str, start: usize, end: usize) -> Range {
    Range::new(position(text, start), position(text, end.max(start)))
}

#[cfg(test)]
mod tests;
