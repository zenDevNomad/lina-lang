//! The Lina language server. Documents are analyzed with the Lina AST and
//! the workspace module graph.
//!
//! Analysis never runs on the async executor: every request and every
//! diagnostics pass runs on the blocking pool inside `catch_unwind`, so a
//! slow or crashing analysis delays only its own answer. Positions are
//! UTF-16 code units, and text sync is incremental.

mod analysis;
mod assist;
mod cancel;
mod lina_imports;
mod scope;
mod text;
mod typing;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite};
use tower_lsp::jsonrpc::Result as LspResult;
use tower_lsp::lsp_types::*;
use tower_lsp::{Client, LanguageServer, LspService, Server};

/// Documents above this size get a warning instead of analysis.
const MAX_ANALYZED_BYTES: usize = 4 * 1024 * 1024;

/// Diagnostics wait this long after the last change, so typing does not
/// queue one analysis per keystroke.
const DIAGNOSTICS_DELAY: Duration = Duration::from_millis(60);

pub use tower_lsp::lsp_types;

/// The diagnostics the server publishes for the document at `path`, an
/// absolute path, with the text `source`, when it is the only open document
/// of a workspace with the folders `roots`. `xtask lsp-parity` compares
/// them with the CLI's errors.
pub fn document_diagnostics(
    path: &std::path::Path,
    source: &str,
    roots: &[PathBuf],
) -> Vec<Diagnostic> {
    let Ok(uri) = Url::from_file_path(path) else {
        return Vec::new();
    };
    let texts = HashMap::from([(uri.clone(), source.to_owned())]);
    analysis::collect_workspace_diagnostics(&uri, &texts, roots)
        .into_iter()
        .find(|(target, _)| *target == uri)
        .map(|(_, diagnostics)| diagnostics)
        .unwrap_or_default()
}

/// Serves the protocol on a pair of streams until the client sends `exit`
/// or closes the input.
pub async fn serve<I, O>(input: I, output: O)
where
    I: AsyncRead + Unpin,
    O: AsyncWrite,
{
    let (service, socket) = LspService::new(Backend::new);
    let exited = Arc::new(tokio::sync::Notify::new());
    let service = ExitWatch {
        inner: service,
        exited: Arc::clone(&exited),
    };
    // `Server::serve` only notices `exit` when another message arrives.
    tokio::select! {
        () = Server::new(input, output, socket).serve(service) => {}
        () = exited.notified() => {}
    }
}

/// Passes requests through and signals when the client sends `exit`.
struct ExitWatch<S> {
    inner: S,
    exited: Arc<tokio::sync::Notify>,
}

impl<S> tower_service::Service<tower_lsp::jsonrpc::Request> for ExitWatch<S>
where
    S: tower_service::Service<tower_lsp::jsonrpc::Request>,
{
    type Response = S::Response;
    type Error = S::Error;
    type Future = S::Future;

    fn poll_ready(
        &mut self,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, request: tower_lsp::jsonrpc::Request) -> Self::Future {
        let exit = request.method() == "exit";
        let future = self.inner.call(request);
        if exit {
            self.exited.notify_one();
        }
        future
    }
}

struct DocumentMeta {
    version: i32,
}

#[derive(Default)]
struct State {
    /// Shared with running analyses; replaced copy-on-write on changes.
    texts: Arc<HashMap<Url, String>>,
    meta: HashMap<Url, DocumentMeta>,
    roots: Arc<Vec<PathBuf>>,
    /// The token of each document's diagnostics run in progress, raised
    /// when a newer edit schedules another.
    diagnosing: HashMap<Url, cancel::Token>,
}

/// What an analysis sees: every open document, and the one it is about.
struct Snapshot {
    uri: Url,
    texts: Arc<HashMap<Url, String>>,
    version: i32,
    roots: Arc<Vec<PathBuf>>,
}

impl Snapshot {
    fn text(&self) -> &str {
        self.texts.get(&self.uri).map_or("", String::as_str)
    }

    fn too_large(&self) -> bool {
        self.text().len() > MAX_ANALYZED_BYTES
    }

    /// The open documents, for workspace analysis.
    fn workspace(&self) -> typing::Workspace {
        typing::Workspace {
            uri: self.uri.clone(),
            roots: Arc::clone(&self.roots),
            documents: Arc::clone(&self.texts),
        }
    }

    /// The diagnostics of this document that overlap `range`, as the
    /// diagnostics pass reports them.
    fn diagnostics_in(&self, range: Range) -> Vec<Diagnostic> {
        let found = analysis::collect_workspace_diagnostics(&self.uri, &self.texts, &self.roots)
            .into_iter()
            .find(|(uri, _)| *uri == self.uri)
            .map(|(_, diagnostics)| diagnostics)
            .unwrap_or_default();
        let key = |position: Position| (position.line, position.character);
        found
            .into_iter()
            .filter(|diagnostic| {
                key(diagnostic.range.start) <= key(range.end)
                    && key(range.start) <= key(diagnostic.range.end)
            })
            .collect()
    }
}

struct Backend {
    client: Client,
    state: Arc<Mutex<State>>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    // A panic never happens while the lock is held, but a poisoned lock must
    // not take the server down either.
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Runs `work` on the blocking pool. A panic becomes `None` and a log message.
async fn guarded<T, F>(client: &Client, what: &str, work: F) -> Option<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    guarded_with(client, what, cancel::Token::default(), work).await
}

/// As [`guarded`], with the token the analysis polls. Dropping the future
/// (a cancelled request) raises it, so the analysis stops at its next
/// checkpoint; a cancelled analysis gives `None`.
async fn guarded_with<T, F>(client: &Client, what: &str, token: cancel::Token, work: F) -> Option<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let raise_on_drop = cancel::CancelOnDrop(token.clone());
    let inner = token.clone();
    let joined = tokio::task::spawn_blocking(move || {
        cancel::with_token(inner, || {
            // The passes over a tree recurse once per level of it.
            lina_parser::with_stack(|| std::panic::catch_unwind(AssertUnwindSafe(work)))
        })
    })
    .await;
    let cancelled = token.is_cancelled();
    drop(raise_on_drop);
    if cancelled {
        return None;
    }
    match joined {
        Ok(Ok(value)) => Some(value),
        Ok(Err(panic)) => {
            let message = panic
                .downcast_ref::<&str>()
                .map(|message| (*message).to_owned())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "unknown panic".to_owned());
            client
                .log_message(
                    MessageType::ERROR,
                    format!("lina-lsp: {what} failed: {message}"),
                )
                .await;
            None
        }
        Err(error) => {
            client
                .log_message(
                    MessageType::ERROR,
                    format!("lina-lsp: {what} failed: {error}"),
                )
                .await;
            None
        }
    }
}

impl Backend {
    fn new(client: Client) -> Backend {
        Backend {
            client,
            state: Arc::new(Mutex::new(State::default())),
        }
    }

    fn snapshot(&self, uri: &Url) -> Option<Snapshot> {
        snapshot(&self.state, uri)
    }

    /// Runs a request on a snapshot of `uri`; `None` when the document is
    /// not open, too large, or the analysis panicked.
    async fn request<T, F>(&self, uri: &Url, what: &str, work: F) -> Option<T>
    where
        T: Send + 'static,
        F: FnOnce(&Snapshot) -> Option<T> + Send + 'static,
    {
        let snapshot = self.snapshot(uri)?;
        if snapshot.too_large() {
            return None;
        }
        guarded(&self.client, what, move || work(&snapshot))
            .await
            .flatten()
    }

    /// Publishes diagnostics for `uri` after a short delay, unless the
    /// document changed again in the meantime.
    fn schedule_diagnostics(&self, uri: Url) {
        let client = self.client.clone();
        let state = Arc::clone(&self.state);
        // A newer edit stops the run for the old text.
        let token = cancel::Token::default();
        if let Some(previous) = lock(&state).diagnosing.insert(uri.clone(), token.clone()) {
            previous.cancel();
        }
        tokio::spawn(async move {
            tokio::time::sleep(DIAGNOSTICS_DELAY).await;
            if token.is_cancelled() {
                return;
            }
            let Some(snapshot) = snapshot(&state, &uri) else {
                return;
            };
            let version = snapshot.version;
            let published = if snapshot.too_large() {
                Some(vec![(uri.clone(), vec![too_large_warning()])])
            } else {
                guarded_with(&client, "diagnostics", token, move || {
                    diagnostics(&snapshot)
                })
                .await
            };
            let Some(published) = published else {
                return;
            };
            let current = lock(&state).meta.get(&uri).map(|meta| meta.version);
            if current != Some(version) {
                return;
            }
            for (target, diagnostics) in published {
                let version = (target == uri).then_some(version);
                client
                    .publish_diagnostics(target, diagnostics, version)
                    .await;
            }
        });
    }
}

fn snapshot(state: &Mutex<State>, uri: &Url) -> Option<Snapshot> {
    let state = lock(state);
    let meta = state.meta.get(uri)?;
    Some(Snapshot {
        uri: uri.clone(),
        texts: Arc::clone(&state.texts),
        version: meta.version,
        roots: Arc::clone(&state.roots),
    })
}

fn too_large_warning() -> Diagnostic {
    Diagnostic {
        range: Range::default(),
        severity: Some(DiagnosticSeverity::WARNING),
        source: Some("lina".to_owned()),
        message: format!(
            "this document is larger than {} MiB, so it is not analyzed",
            MAX_ANALYZED_BYTES / (1024 * 1024)
        ),
        ..Diagnostic::default()
    }
}

fn diagnostics(snapshot: &Snapshot) -> Vec<(Url, Vec<Diagnostic>)> {
    let texts: HashMap<Url, String> = snapshot
        .texts
        .iter()
        .map(|(uri, text)| (uri.clone(), text.clone()))
        .collect();
    analysis::collect_workspace_diagnostics(&snapshot.uri, &texts, &snapshot.roots)
}

fn offset_of(snapshot: &Snapshot, position: Position) -> Option<usize> {
    text::position_to_offset(snapshot.text(), position)
}

fn workspace_roots(params: &InitializeParams) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = params
        .workspace_folders
        .iter()
        .flatten()
        .filter_map(|folder| folder.uri.to_file_path().ok())
        .collect();
    #[allow(deprecated)]
    if roots.is_empty()
        && let Some(root) = params
            .root_uri
            .as_ref()
            .and_then(|uri| uri.to_file_path().ok())
    {
        roots.push(root);
    }
    roots
}

#[tower_lsp::async_trait]
impl LanguageServer for Backend {
    async fn initialize(&self, params: InitializeParams) -> LspResult<InitializeResult> {
        lock(&self.state).roots = Arc::new(workspace_roots(&params));
        Ok(InitializeResult {
            server_info: Some(ServerInfo {
                name: "lina-lsp".to_owned(),
                version: Some(env!("CARGO_PKG_VERSION").to_owned()),
            }),
            capabilities: ServerCapabilities {
                position_encoding: Some(PositionEncodingKind::UTF16),
                text_document_sync: Some(TextDocumentSyncCapability::Options(
                    TextDocumentSyncOptions {
                        open_close: Some(true),
                        change: Some(TextDocumentSyncKind::INCREMENTAL),
                        // Saves can change modules other documents import.
                        save: Some(TextDocumentSyncSaveOptions::Supported(true)),
                        ..TextDocumentSyncOptions::default()
                    },
                )),
                document_formatting_provider: Some(OneOf::Left(true)),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                code_action_provider: Some(CodeActionProviderCapability::Options(
                    CodeActionOptions {
                        code_action_kinds: Some(vec![CodeActionKind::QUICKFIX]),
                        work_done_progress_options: WorkDoneProgressOptions::default(),
                        resolve_provider: Some(false),
                    },
                )),
                inlay_hint_provider: Some(OneOf::Left(true)),
                definition_provider: Some(OneOf::Left(true)),
                references_provider: Some(OneOf::Left(true)),
                rename_provider: Some(OneOf::Right(RenameOptions {
                    prepare_provider: Some(true),
                    work_done_progress_options: WorkDoneProgressOptions::default(),
                })),
                document_highlight_provider: Some(OneOf::Left(true)),
                document_symbol_provider: Some(OneOf::Left(true)),
                workspace_symbol_provider: Some(OneOf::Left(true)),
                folding_range_provider: Some(FoldingRangeProviderCapability::Simple(true)),
                selection_range_provider: Some(SelectionRangeProviderCapability::Simple(true)),
                document_link_provider: Some(DocumentLinkOptions {
                    resolve_provider: Some(false),
                    work_done_progress_options: WorkDoneProgressOptions::default(),
                }),
                signature_help_provider: Some(SignatureHelpOptions {
                    trigger_characters: Some(vec!["(".to_owned(), ",".to_owned()]),
                    retrigger_characters: Some(vec![",".to_owned()]),
                    work_done_progress_options: WorkDoneProgressOptions::default(),
                }),
                semantic_tokens_provider: Some(
                    SemanticTokensServerCapabilities::SemanticTokensOptions(
                        SemanticTokensOptions {
                            work_done_progress_options: WorkDoneProgressOptions::default(),
                            legend: analysis::semantic_token_legend(),
                            range: None,
                            full: Some(SemanticTokensFullOptions::Bool(true)),
                        },
                    ),
                ),
                completion_provider: Some(CompletionOptions {
                    resolve_provider: Some(false),
                    trigger_characters: Some(vec![".".to_owned(), ":".to_owned(), "\"".to_owned()]),
                    ..CompletionOptions::default()
                }),
                ..ServerCapabilities::default()
            },
        })
    }

    async fn initialized(&self, _: InitializedParams) {
        self.client
            .log_message(MessageType::INFO, "lina-lsp initialized")
            .await;
    }

    async fn shutdown(&self) -> LspResult<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        let document = params.text_document;
        {
            let mut state = lock(&self.state);
            Arc::make_mut(&mut state.texts).insert(document.uri.clone(), document.text);
            state.meta.insert(
                document.uri.clone(),
                DocumentMeta {
                    version: document.version,
                },
            );
        }
        self.schedule_diagnostics(document.uri);
    }

    async fn did_change(&self, params: DidChangeTextDocumentParams) {
        let uri = params.text_document.uri;
        let applied = {
            let mut state = lock(&self.state);
            let State { texts, meta, .. } = &mut *state;
            match (Arc::make_mut(texts).get_mut(&uri), meta.get_mut(&uri)) {
                (Some(text), Some(meta)) => {
                    if params.text_document.version <= meta.version {
                        return;
                    }
                    if text::apply_changes(text, params.content_changes) {
                        meta.version = params.text_document.version;
                        true
                    } else {
                        false
                    }
                }
                _ => true,
            }
        };
        if !applied {
            self.client
                .log_message(
                    MessageType::WARNING,
                    format!("lina-lsp: discarded an invalid change to {uri}. Reopen the document."),
                )
                .await;
            return;
        }
        self.schedule_diagnostics(uri);
    }

    async fn did_save(&self, _: DidSaveTextDocumentParams) {
        typing::cache::invalidate();
    }

    async fn did_change_watched_files(&self, _: DidChangeWatchedFilesParams) {
        typing::cache::invalidate();
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        let uri = params.text_document.uri;
        {
            let mut state = lock(&self.state);
            Arc::make_mut(&mut state.texts).remove(&uri);
            state.meta.remove(&uri);
            if let Some(running) = state.diagnosing.remove(&uri) {
                running.cancel();
            }
        }
        self.client.publish_diagnostics(uri, Vec::new(), None).await;
    }

    async fn formatting(
        &self,
        params: DocumentFormattingParams,
    ) -> LspResult<Option<Vec<TextEdit>>> {
        Ok(self
            .request(&params.text_document.uri, "formatting", |snapshot| {
                analysis::formatting(snapshot.text())
            })
            .await)
    }

    async fn hover(&self, params: HoverParams) -> LspResult<Option<Hover>> {
        let TextDocumentPositionParams {
            text_document,
            position,
        } = params.text_document_position_params;
        Ok(self
            .request(&text_document.uri, "hover", move |snapshot| {
                let offset = offset_of(snapshot, position)?;
                let workspace = snapshot.workspace();
                analysis::hover(snapshot.text(), offset, &workspace)
            })
            .await)
    }

    async fn goto_definition(
        &self,
        params: GotoDefinitionParams,
    ) -> LspResult<Option<GotoDefinitionResponse>> {
        let TextDocumentPositionParams {
            text_document,
            position,
        } = params.text_document_position_params;
        Ok(self
            .request(&text_document.uri, "definition", move |snapshot| {
                let offset = offset_of(snapshot, position)?;
                let location = analysis::definition_location(
                    &snapshot.uri,
                    snapshot.text(),
                    offset,
                    &snapshot.texts,
                );
                location.map(GotoDefinitionResponse::Scalar)
            })
            .await)
    }

    async fn references(&self, params: ReferenceParams) -> LspResult<Option<Vec<Location>>> {
        let TextDocumentPositionParams {
            text_document,
            position,
        } = params.text_document_position;
        Ok(self
            .request(&text_document.uri, "references", move |snapshot| {
                let offset = offset_of(snapshot, position)?;
                let locations = analysis::reference_locations(
                    &snapshot.uri,
                    snapshot.text(),
                    offset,
                    &snapshot.texts,
                );
                (!locations.is_empty()).then_some(locations)
            })
            .await)
    }

    async fn rename(&self, params: RenameParams) -> LspResult<Option<WorkspaceEdit>> {
        let TextDocumentPositionParams {
            text_document,
            position,
        } = params.text_document_position;
        let new_name = params.new_name;
        Ok(self
            .request(&text_document.uri, "rename", move |snapshot| {
                let offset = offset_of(snapshot, position)?;
                analysis::rename_workspace_edit(
                    &snapshot.uri,
                    snapshot.text(),
                    offset,
                    &snapshot.texts,
                    &new_name,
                )
            })
            .await)
    }

    async fn prepare_rename(
        &self,
        params: TextDocumentPositionParams,
    ) -> LspResult<Option<PrepareRenameResponse>> {
        let position = params.position;
        Ok(self
            .request(
                &params.text_document.uri,
                "prepareRename",
                move |snapshot| {
                    let offset = offset_of(snapshot, position)?;
                    analysis::prepare_rename(
                        &snapshot.uri,
                        snapshot.text(),
                        offset,
                        &snapshot.texts,
                    )
                },
            )
            .await)
    }

    async fn document_highlight(
        &self,
        params: DocumentHighlightParams,
    ) -> LspResult<Option<Vec<DocumentHighlight>>> {
        let TextDocumentPositionParams {
            text_document,
            position,
        } = params.text_document_position_params;
        Ok(self
            .request(&text_document.uri, "documentHighlight", move |snapshot| {
                let offset = offset_of(snapshot, position)?;
                let highlights = analysis::document_highlights(
                    &snapshot.uri,
                    snapshot.text(),
                    offset,
                    &snapshot.texts,
                );
                (!highlights.is_empty()).then_some(highlights)
            })
            .await)
    }

    async fn document_symbol(
        &self,
        params: DocumentSymbolParams,
    ) -> LspResult<Option<DocumentSymbolResponse>> {
        Ok(self
            .request(&params.text_document.uri, "documentSymbol", |snapshot| {
                let symbols = analysis::document_symbols(snapshot.text());
                Some(DocumentSymbolResponse::Nested(symbols))
            })
            .await)
    }

    #[allow(deprecated)]
    async fn symbol(
        &self,
        params: WorkspaceSymbolParams,
    ) -> LspResult<Option<Vec<SymbolInformation>>> {
        let texts = Arc::clone(&lock(&self.state).texts);
        let query = params.query;
        Ok(guarded(&self.client, "workspace symbols", move || {
            let texts: HashMap<Url, String> = texts
                .iter()
                .filter(|(_, text)| text.len() <= MAX_ANALYZED_BYTES)
                .map(|(uri, text)| (uri.clone(), text.clone()))
                .collect();
            analysis::workspace_symbol_items(&texts, &query)
        })
        .await)
    }

    async fn completion(&self, params: CompletionParams) -> LspResult<Option<CompletionResponse>> {
        let TextDocumentPositionParams {
            text_document,
            position,
        } = params.text_document_position;
        Ok(self
            .request(&text_document.uri, "completion", move |snapshot| {
                let offset = offset_of(snapshot, position)?;
                let items = analysis::completion_items(
                    &snapshot.uri,
                    snapshot.text(),
                    offset,
                    &snapshot.texts,
                    &snapshot.workspace(),
                );
                Some(CompletionResponse::Array(items))
            })
            .await)
    }

    async fn semantic_tokens_full(
        &self,
        params: SemanticTokensParams,
    ) -> LspResult<Option<SemanticTokensResult>> {
        Ok(self
            .request(&params.text_document.uri, "semanticTokens", |snapshot| {
                Some(SemanticTokensResult::Tokens(analysis::semantic_tokens(
                    snapshot.text(),
                )))
            })
            .await)
    }

    async fn folding_range(
        &self,
        params: FoldingRangeParams,
    ) -> LspResult<Option<Vec<FoldingRange>>> {
        Ok(self
            .request(&params.text_document.uri, "foldingRange", |snapshot| {
                Some(analysis::folding_ranges(snapshot.text()))
            })
            .await)
    }

    async fn selection_range(
        &self,
        params: SelectionRangeParams,
    ) -> LspResult<Option<Vec<SelectionRange>>> {
        let positions = params.positions;
        Ok(self
            .request(
                &params.text_document.uri,
                "selectionRange",
                move |snapshot| {
                    Some(
                        positions
                            .into_iter()
                            .map(|position| {
                                analysis::selection_range_chain(snapshot.text(), position)
                            })
                            .collect(),
                    )
                },
            )
            .await)
    }

    async fn signature_help(
        &self,
        params: SignatureHelpParams,
    ) -> LspResult<Option<SignatureHelp>> {
        let TextDocumentPositionParams {
            text_document,
            position,
        } = params.text_document_position_params;
        Ok(self
            .request(&text_document.uri, "signatureHelp", move |snapshot| {
                let offset = offset_of(snapshot, position)?;
                analysis::signature_help(snapshot.text(), offset)
            })
            .await)
    }

    async fn code_action(&self, params: CodeActionParams) -> LspResult<Option<CodeActionResponse>> {
        let range = params.range;
        let reported = params.context.diagnostics;
        Ok(self
            .request(&params.text_document.uri, "codeAction", move |snapshot| {
                let unknown = |diagnostic: &Diagnostic| {
                    diagnostic.code == Some(NumberOrString::String("LC003".to_owned()))
                };
                let mut diagnostics: Vec<Diagnostic> =
                    reported.into_iter().filter(|d| unknown(d)).collect();
                if diagnostics.is_empty() {
                    diagnostics = snapshot
                        .diagnostics_in(range)
                        .into_iter()
                        .filter(|d| unknown(d))
                        .collect();
                }
                let workspace = snapshot.workspace();
                Some(analysis::code_actions(
                    snapshot.text(),
                    &diagnostics,
                    &workspace,
                ))
            })
            .await)
    }

    async fn inlay_hint(&self, params: InlayHintParams) -> LspResult<Option<Vec<InlayHint>>> {
        let range = params.range;
        Ok(self
            .request(&params.text_document.uri, "inlayHint", move |snapshot| {
                let workspace = snapshot.workspace();
                Some(analysis::inlay_hints(snapshot.text(), range, &workspace))
            })
            .await)
    }

    async fn document_link(
        &self,
        params: DocumentLinkParams,
    ) -> LspResult<Option<Vec<DocumentLink>>> {
        Ok(self
            .request(&params.text_document.uri, "documentLink", |snapshot| {
                Some(analysis::document_links(&snapshot.uri, snapshot.text()))
            })
            .await)
    }
}
