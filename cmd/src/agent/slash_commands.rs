//! The slash commands of the terminal agent (`/help`, `/model`, `/compact` and the rest): moved
//! here from `mod.rs` unchanged.

use super::*;

impl Agent {
    /// Commands use the same implementation in both terminal modes.
    pub(super) fn command(&mut self, text: &str) -> Option<bool> {
        let message = match text {
            "/bye" | "/exit" => return Some(true),
            "/?" | "/help" => commands::help(&commands::workflows(&self.tools.workspace)),
            "/theme" => {
                self.display.emit(Event::Themes);
                return Some(false);
            }
            "/clear" => {
                self.history.clear();
                self.tools.sent.clear();
                self.last_message = None;
                // The cleared conversation stays saved (with its checkpoints); the next request starts a new one
                self.session_id = sessions::new_id();
                self.tools.checkpoints = checkpoints::Checkpoints::open(sessions::checkpoints_dir(&self.session_id));
                "Conversation cleared.".into()
            }
            "/plan" if self.session.provider.is_some() => {
                crate::chat::provider::summary(&self.session.provider.as_ref().unwrap().target)
            }
            "/plan" => {
                let plan = &self.session.plan;
                format!("{}
context    {}", plan.summary(), plan.context_reason)
            }
            "/memory" => instructions::summary(
                &self.tools.workspace,
                &self.layout,
                Some(&cluaiz_core::EnvironmentManager::current().global_dir),
            ),
            "/init" => match instructions::init_target(&self.tools.workspace) {
                Err(already) => already,
                Ok(_) => return None,
            },
            "/skills" => self.tools.skills_summary(),
            "/rules" => self.settings.summary(&self.tools.rules),
            "/sessions" => {
                let saved = sessions::list(self.tools.root());
                if saved.is_empty() {
                    "No saved conversations in this folder yet.".into()
                } else {
                    let rows: Vec<String> = saved
                        .iter()
                        .take(15)
                        .map(|s| format!("{}  {}  {:>3} messages  {}{}", s.id, s.updated, s.messages.len(), s.title, if s.id == self.session_id { "  (this one)" } else { "" }))
                        .collect();
                    format!("{}\nGo on with one: cluaiz agent --resume <id>   (the last one: --continue)", rows.join("\n"))
                }
            }
            "/compact" => return None,
            _ if text.starts_with("/model ") => return None,
            _ if text.starts_with("/effort") => {
                let level = text.trim_start_matches("/effort").trim();
                match cluaiz_core::ThinkingBudget::parse(level) {
                    Ok(effort) => {
                        self.session.options.effort = Some(effort);
                        format!("Thinking effort: {level}.")
                    }
                    Err(_) => "Choose: /effort auto | low | medium | high | max (or a number of tokens)".into(),
                }
            }
            _ if text.starts_with("/mode") => {
                use clap::ValueEnum;
                let value = text.trim_start_matches("/mode").trim();
                // The App's three modes: saved globally, so the App and every agent use them too
                if matches!(value, "full_access" | "sandboxed" | "strict") {
                    let mut permissions = cluaiz_security::PermissionSchema::load();
                    permissions.agent_security_mode = value.to_owned();
                    let saved = permissions.save();
                    let (mode, strict) = tools::Mode::from_global(value);
                    self.tools.set_mode(mode);
                    self.tools.strict = strict;
                    self.display.emit(Event::Ready(self.status()));
                    return match saved {
                        Ok(()) => { self.display.emit(Event::Message("Agent".into(), format!("Security mode: {} (saved for the App and every agent).", self.status_mode()))); Some(false) }
                        Err(error) => { self.display.emit(Event::Message("Agent".into(), format!("Mode set for this session; not saved: {error}"))); Some(false) }
                    };
                }
                match tools::Mode::from_str(value, true) {
                    Ok(mode) => {
                        self.tools.set_mode(mode);
                        self.display.emit(Event::Ready(self.status()));
                        format!("Mode: {}.", mode.label())
                    }
                    Err(_) => format!("Mode now: {}. Choose: /mode full_access | sandboxed | strict (saved), or plan | accept-edits (this session)", self.status_mode()),
                }
            }
            "/undo" => {
                let root = self.tools.root().to_path_buf();
                let show = |path: &std::path::Path| path.strip_prefix(&root).unwrap_or(path).display().to_string().replace('\\', "/");
                match self.tools.checkpoints.undo(show) {
                    Ok(done) => {
                        // The model is told, so it does not build on the undone change
                        self.history.push(message("user", format!("(The user undid your last file changes. {done}. Read the files again before changing them.)")));
                        self.history.push(message("assistant", "Understood.".into()));
                        done
                    }
                    Err(nothing) => nothing,
                }
            }
            _ if text == "/rewind" || text.starts_with("/rewind ") => {
                let root = self.tools.root().to_path_buf();
                let show = |path: &std::path::Path| path.strip_prefix(&root).unwrap_or(path).display().to_string().replace('\\', "/");
                match text.trim_start_matches("/rewind").trim() {
                    "" => self.tools.checkpoints.list(show),
                    number => match number.parse::<usize>() {
                        Err(_) => "Use /rewind to list the checkpoints, /rewind <n> to go back to before request n.".into(),
                        Ok(number) => match self.tools.checkpoints.rewind(number, show) {
                            Ok((done, messages_before)) => {
                                // The conversation goes back to the same point as the files
                                self.history.truncate(messages_before);
                                if let Err(error) = sessions::save(&root, &self.session_id, &self.session.model_id, &self.history) {
                                    self.display.emit(Event::Message("Session".into(), format!("Not saved: {error}")));
                                }
                                format!("{done}. The conversation is back to before request {number}.")
                            }
                            Err(error) => error,
                        },
                    },
                }
            }
            "/diff" => diff(self.tools.root(), &self.tools.checkpoints.last_files()),
            _ if text == "/code" || text.starts_with("/code ") => {
                let target = text.trim_start_matches("/code").trim();
                open_in_vscode(self.tools.root(), target, &self.tools.checkpoints.last_files())
            }
            "/yes" => {
                self.tools.set_mode(tools::Mode::Full);
                "Changes and commands now run without asking (existing hard denials still apply)."
                    .into()
            }
            "/ask" => {
                self.tools.require_approval();
                "Each change and command asks first.".into()
            }
            "/strict" => {
                self.tools.require_approval();
                self.tools.strict = true;
                format!("Strict approvals: every built-in tool asks, including workspace reads.\n{}", cluaiz_agents::execution::os_sandbox::status_line())
            }
            "/permissions" => format!("Ask: workspace reads run; changes/commands ask.\nStrict: every built-in tool asks.\n/ask · /strict · /yes (session grants).\n{}", cluaiz_agents::execution::os_sandbox::status_line()),
            "/think" | "/think on" | "/think off" | "/think auto" => {
                use cluaiz_core::FeatureState;
                let current = self.session.options.think.unwrap_or(cluaiz_core::Settings::current().optimization.think_mode);
                let mode = match text { "/think on" => FeatureState::On, "/think off" => FeatureState::Off,
                    "/think auto" => FeatureState::Auto, _ if current == FeatureState::Off => FeatureState::On, _ => FeatureState::Off };
                self.session.options.think = Some(mode);
                format!("Thinking {} for the next request (subject to the selected model's capabilities).", mode.name())
            }
            // A project workflow runs as a request (turn_prepared)
            _ if self.workflow(text).is_some() => return None,
            _ if text.starts_with('/') => format!("Unknown command {text}; use /help"),
            _ => return None,
        };
        self.display.emit(Event::Message("Agent".into(), message));
        Some(false)
    }
}
