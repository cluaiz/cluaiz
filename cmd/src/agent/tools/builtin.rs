//! The bodies of the built-in tools (read, list, search, write, edit, run): moved here from
//! `tools.rs` unchanged; `tools.rs` keeps the tool list, the dispatcher and the approval rules.

use super::*;

impl Tools {
    pub(super) fn read_file(
        &mut self,
        path: &str,
        offset: Option<usize>,
        limit: Option<usize>,
    ) -> Result<(String, String), String> {
        let file = self.resolve(path)?;
        let range = match (offset, limit) {
            (None, None) => String::new(),
            (offset, limit) => format!("lines: from {}, at most {}", offset.unwrap_or(1), limit.unwrap_or(READ_LINES)),
        };
        self.authorize_read("read_file", &file, &range)?;
        let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", self.show(&file)))?;
        if bytes.iter().take(8000).any(|b| *b == 0) {
            return Err("a binary file, not text".into());
        }
        let text = String::from_utf8_lossy(&bytes);
        let lines: Vec<&str> = text.lines().collect();
        let first = offset.unwrap_or(1).max(1);
        let limit = limit.unwrap_or(READ_LINES).max(1);
        let shown: Vec<String> = lines
            .iter()
            .enumerate()
            .skip(first - 1)
            .take(limit)
            .map(|(i, l)| format!("{:>5}\t{}", i + 1, l))
            .collect();
        let mut out = shown.join("\n");
        let last = first - 1 + shown.len();
        if last < lines.len() {
            out.push_str(&format!(
                "\n({} more lines: read with offset {})",
                lines.len() - last,
                last + 1
            ));
        }
        if lines.is_empty() {
            out = "(empty file)".into();
        }
        Ok((format!("{} lines", shown.len()), out))
    }

    pub(super) fn list_dir(&mut self, path: &str) -> Result<(String, String), String> {
        let dir = self.resolve(path)?;
        self.authorize_read("list_dir", &dir, "")?;
        let entries = directory_entries(&dir).map_err(|error| error.to_string())?;
        let total = entries.len();
        let mut out: Vec<String> = entries
            .into_iter()
            .take(LIST_ENTRIES)
            .map(|(d, n)| if d { format!("{n}/") } else { n })
            .collect();
        if total > LIST_ENTRIES {
            out.push("(more entries; narrow the folder)".into());
        }
        Ok((
            format!(
                "{}{} entries",
                total.min(LIST_ENTRIES),
                if total > LIST_ENTRIES { "+" } else { "" }
            ),
            if out.is_empty() {
                "(empty folder)".into()
            } else {
                out.join("\n")
            },
        ))
    }

    pub(super) fn search(
        &mut self,
        pattern: &str,
        path: &str,
        glob: Option<String>,
    ) -> Result<(String, String), String> {
        let start = self.resolve(path)?;
        let details = match &glob {
            Some(glob) => format!("pattern: {pattern}\nfiles: {glob}"),
            None => format!("pattern: {pattern}"),
        };
        self.authorize_read("search", &start, &details)?;
        let re = regex::Regex::new(pattern)
            .or_else(|_| regex::Regex::new(&regex::escape(pattern)))
            .map_err(|e| e.to_string())?;
        let name_matches = |name: &str| match glob.as_deref() {
            Some(g) => match g.strip_prefix('*') {
                Some(suffix) => name.ends_with(suffix),
                None => name == g,
            },
            None => true,
        };
        let mut hits = Vec::new();
        let mut more = 0usize;
        let walker = walkdir::WalkDir::new(&start).into_iter().filter_entry(|e| {
            e.depth() == 0
                || !(e.file_type().is_dir()
                    && SKIP_DIRS.contains(&e.file_name().to_string_lossy().as_ref()))
        });
        for entry in walker.flatten() {
            if !entry.file_type().is_file() || !name_matches(&entry.file_name().to_string_lossy()) {
                continue;
            }
            if entry
                .metadata()
                .map(|m| m.len() > 2_000_000)
                .unwrap_or(true)
            {
                continue;
            }
            let Ok(bytes) = std::fs::read(entry.path()) else {
                continue;
            };
            if bytes.iter().take(8000).any(|b| *b == 0) {
                continue;
            }
            let text = String::from_utf8_lossy(&bytes);
            for (i, line) in text.lines().enumerate() {
                if re.is_match(line) {
                    if hits.len() < SEARCH_HITS {
                        let line: String = line.trim().chars().take(200).collect();
                        hits.push(format!("{}:{}: {}", self.show(entry.path()), i + 1, line));
                    } else {
                        more += 1;
                    }
                }
            }
        }
        let count = hits.len() + more;
        if more > 0 {
            hits.push(format!("({more} more matches: narrow the search)"));
        }
        Ok((
            format!("{count} matches"),
            if hits.is_empty() {
                "No matches.".into()
            } else {
                hits.join("\n")
            },
        ))
    }

    pub(super) fn write_file(&mut self, path: &str, content: &str) -> Result<(String, String), String> {
        let file = self.resolve(path)?;
        let exists = file.exists();
        let lines = content.lines().count();
        // What it replaces: the diff shows removed lines too, not the whole file as added
        let old = if exists { std::fs::read_to_string(&file).unwrap_or_default() } else { String::new() };
        let diff = super::super::line_diff::lines(&old, content);
        self.display.emit(Event::Diff(diff.clone()));
        self.ask(
            "write_file",
            &format!(
                "{} {}\n{diff}",
                if exists { "replace" } else { "create" },
                cluaiz_api::cep::roots::display(&file)
            ),
        )?;
        self.check_running()?;
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        self.checkpoints.before_write(&file);
        std::fs::write(&file, content).map_err(|e| format!("{}: {e}", self.show(&file)))?;
        let what = if exists { "replaced" } else { "created" };
        Ok((
            format!("{what}, {lines} lines"),
            format!("{} {what} ({lines} lines).", self.show(&file)),
        ))
    }

    pub(super) fn edit_file(
        &mut self,
        path: &str,
        old: &str,
        new: &str,
        replace_all: bool,
    ) -> Result<(String, String), String> {
        let file = self.resolve(path)?;
        self.allow_outside("edit_file", &file, "")?;
        let text =
            std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", self.show(&file)))?;
        // A file with Windows line breaks matches text the model wrote with plain ones
        let (old, new) = if !text.contains(old) && text.contains("\r\n") {
            (
                old.replace("\r\n", "\n").replace('\n', "\r\n"),
                new.replace("\r\n", "\n").replace('\n', "\r\n"),
            )
        } else {
            (old.to_string(), new.to_string())
        };
        if old.is_empty() {
            return Err("old_text is empty".into());
        }
        let found = text.matches(&old).count();
        if found == 0 {
            return Err(
                "old_text is not in the file; read the file and copy the text exactly".into(),
            );
        }
        if found > 1 && !replace_all {
            return Err(format!("old_text is in the file {found} times; add the lines around it, or set replace_all"));
        }
        let diff = super::super::line_diff::lines(&old, &new);
        self.display.emit(Event::Diff(diff.clone()));
        self.ask(
            "edit_file",
            &format!("edit {}\n{diff}", cluaiz_api::cep::roots::display(&file)),
        )?;
        self.check_running()?;
        if std::fs::read_to_string(&file).map_err(|error| error.to_string())? != text {
            return Err(
                "File changed while awaiting approval; read it again before editing".into(),
            );
        }
        let updated = if replace_all {
            text.replace(&old, &new)
        } else {
            text.replacen(&old, &new, 1)
        };
        self.checkpoints.before_write(&file);
        std::fs::write(&file, updated).map_err(|e| format!("{}: {e}", self.show(&file)))?;
        let n = if replace_all { found } else { 1 };
        Ok((
            format!("{n} replaced"),
            format!("{} edited ({n} replaced).", self.show(&file)),
        ))
    }

    pub(super) async fn run_command(
        &mut self,
        command: &str,
        timeout: usize,
        interactive: bool,
    ) -> Result<(String, String), String> {
        let mode =
            match ExecutionPolicy::evaluate(command, &self.root, SecurityMode::RequireApproval) {
                PolicyDecision::Deny { reason } => return Err(format!("refused: {reason}")),
                PolicyDecision::Allow => {
                    if self.strict {
                        self.ask("run_command", command)?;
                    }
                    SecurityMode::RequireApproval
                }
                PolicyDecision::AskConfirmation { .. } => {
                    self.ask(
                        "run_command",
                        &format!(
                            "{}\nin {}",
                            command,
                            cluaiz_api::cep::roots::display(&self.root)
                        ),
                    )?;
                    SecurityMode::AlwaysAllow
                }
            };
        self.execute(command, mode, timeout, true, interactive).await
    }

    /// `!<command>` typed by the user: runs without asking (they typed it) and returns the exit and
    /// output, which the conversation keeps so the model knows what happened
    pub async fn run_user_command(&mut self, command: &str) -> (bool, String) {
        match self.execute(command, SecurityMode::AlwaysAllow, 600, false, true).await {
            Ok((_, out)) => (true, out),
            Err(out) => (false, out),
        }
    }

    /// `live`: show the output under the tool's row while it runs (run_command).
    /// `interactive`: in a real terminal whose keyboard is the user's, when there is a screen to
    /// type on; without one (headless) the command has no input, as any other.
    pub(super) async fn execute(&mut self, command: &str, mode: SecurityMode, timeout: usize, live: bool, interactive: bool) -> Result<(String, String), String> {
        // Ctrl+C stops the command (the handler sets the cancel signal while this runs)
        let (cancel, cancel_rx) = CancelHandle::new();
        self.check_running()?;
        crate::chat::GENERATING.store(true, Ordering::SeqCst);
        let display = self.display.clone();
        let watcher = tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                if display.closing()
                    || display.interrupted()
                    || cluaiz_core::GLOBAL_CANCEL_SIGNAL.load(Ordering::SeqCst)
                {
                    cancel.cancel();
                    break;
                }
            }
        });
        let (line_tx, mut line_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let shown = self.display.clone();
        let forward = tokio::spawn(async move {
            while let Some(line) = line_rx.recv().await {
                shown.emit(Event::ToolOutput(line));
            }
        });
        let result = if interactive && self.display.screen_enabled() {
            let (keys, key_rx) = tokio::sync::mpsc::unbounded_channel();
            self.display.emit(Event::CommandInput(Some(keys)));
            let run = SandboxTerminalRunner::execute_interactive(command, &self.root, mode, timeout as u64, cancel_rx, line_tx, key_rx).await;
            self.display.emit(Event::CommandInput(None));
            run
        } else {
            SandboxTerminalRunner::execute_streaming(
                command,
                &self.root,
                mode,
                None,
                None,
                Some(timeout as u64),
                Some(cancel_rx),
                live.then_some(line_tx),
                None,
            )
            .await
        };
        watcher.abort();
        let _ = forward.await;
        crate::chat::GENERATING.store(false, Ordering::SeqCst);
        cluaiz_core::GLOBAL_CANCEL_SIGNAL.store(false, Ordering::SeqCst);
        let run = result.map_err(|e| e.to_string())?;
        self.cancelled = run.cancelled;
        let mut out = format!("Exit code {}", run.exit_code);
        if run.cancelled {
            out.push_str(" (stopped)");
        }
        if let Some(info) = &run.signal_info {
            out.push_str(&format!(" ({info})"));
        }
        if !run.stdout.trim().is_empty() {
            out.push_str(&format!("\nstdout:\n{}", run.stdout.trim_end()));
        }
        if !run.stderr.trim().is_empty() {
            out.push_str(&format!("\nstderr:\n{}", run.stderr.trim_end()));
        }
        let lines = run.stdout.lines().count() + run.stderr.lines().count();
        let state = if run.cancelled {
            "stopped".to_string()
        } else {
            format!("exit {}", run.exit_code)
        };
        if run.cancelled || run.exit_code != 0 {
            return Err(out);
        }
        Ok((format!("{state}, {lines} lines of output"), out))
    }
}
