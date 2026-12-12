//! The terminal agent's side of a turn (`cluaiz_agents::turn::Agent`): moved here from `mod.rs`
//! unchanged; `mod.rs` keeps the agent, its commands and the request around the turn.

use super::*;

/// The terminal agent's part of a turn (`cluaiz_agents::turn`): its message history, its file and
/// command tools, and the terminal display
pub(super) struct CliTurn<'a> {
    pub(super) agent: &'a mut Agent,
    pub(super) schemas: &'a serde_json::Value,
    /// A generation started (a stop before it is "cancelled before generation")
    pub(super) generated: bool,
    /// The next generation is the last one, without tools (`prepare_final_answer`)
    pub(super) final_answer: bool,
}

impl cluaiz_agents::turn::Agent for CliTurn<'_> {
    async fn generate(&mut self, _step: usize) -> anyhow::Result<cluaiz_agents::turn::Generated> {
        use cluaiz_agents::turn::{Generated, ToolCall, Unusable};
        self.generated = true;
        let agent = &mut *self.agent;
        let (answer, report) = loop {
            let mut messages = Vec::with_capacity(agent.history.len() + 2);
            messages.push(message("system", agent.system.clone()));
            messages.extend(agent.history.iter().cloned());
            if self.final_answer {
                final_answer_note(&mut messages);
            }
            let schemas = (!self.final_answer).then_some(self.schemas);
            let mut out = agent.display.output(agent.session.options.show_thinking);
            match agent.session.generate_prepared(messages, schemas, &mut *out).await {
                Ok(done) => break done,
                Err(e) if e.to_string().contains("exceeds the available context") && agent.make_room() => {
                    agent.display.emit(Event::Message(
                        "Context".into(),
                        "Context full: the oldest part of the conversation was left out.".into(),
                    ));
                }
                Err(e) => return Err(anyhow::anyhow!("{e:#}")),
            }
        };
        if agent.session.options.verbose && !agent.display.screen_enabled() {
            print::stats(&report);
        }
        agent.note_usage(&report);
        let (input, output, ms) = report.timings.as_ref().map_or((0, 0, 0), |t| (t.prompt_n.max(0) as u64, t.predicted_n.max(0) as u64, (t.prompt_ms + t.predicted_ms) as u64));
        sessions::record_model_call(&agent.session_id, &agent.session.model_id, agent.session.provider.is_none(), input, output, ms);
        if report.cancelled || agent.display.interrupted() {
            let said = answer.split(cluaiz_core::tool_calls::OPEN).next().unwrap_or_default().to_owned();
            agent.history.push(message("assistant", said.clone()));
            agent.display.emit(Event::Message("Stopped".into(), "Generation cancelled.".into()));
            return Ok(Generated::Stopped { said });
        }
        let (said, calls) = match validation::calls(&answer, report.stop) {
            Ok(found) => found,
            // Not run: the model is told what it wrote and asked again (cluaiz_agents::turn)
            Err(validation::Refused::Unreadable(call)) => {
                agent.display.emit(Event::Message("Tool call".into(), "The model's tool call could not be read; nothing ran, and the model is asked again.".into()));
                let said = answer.split(cluaiz_core::tool_calls::OPEN).next().unwrap_or_default().to_owned();
                return Ok(Generated::Unusable { said, problem: Unusable::UnreadableCall(call) });
            }
            Err(refused) => return Err(anyhow::anyhow!(refused.message())),
        };
        // Only thinking (or nothing): the user would see no answer
        if said.trim().is_empty() && calls.is_empty() && report.stop != "limit" {
            agent.display.emit(Event::Message("Answer".into(), "The model wrote no answer outside its thinking; it is asked again.".into()));
            return Ok(Generated::Unusable { said, problem: Unusable::NoAnswer });
        }
        let calls = calls
            .into_iter()
            .map(|call| ToolCall {
                // What the provider sent with the call (Gemini's thought signature) stays with it
                raw: cluaiz_core::tool_calls::canonical_call_with(&call.name, &call.arguments, call.provider_data.as_ref()),
                name: call.name,
                arguments: call.arguments,
            })
            .collect();
        Ok(Generated::Answer { said, calls })
    }

    async fn call(&mut self, call: &cluaiz_agents::turn::ToolCall) -> cluaiz_agents::turn::CallRun {
        let result = self.agent.tools.run(&call.name, &call.arguments).await;
        self.agent.steps.push(sessions::Step { name: call.name.clone(), call: call.raw.clone(), result: result.clone() });
        cluaiz_agents::turn::CallRun::Done(result)
    }

    fn record_answer(&mut self, said: &str, calls: &[cluaiz_agents::turn::ToolCall]) {
        // Kept in the Engine's form, as the API keeps a conversation with calls
        let mut kept = said.to_owned();
        for call in calls {
            kept.push('\n');
            kept.push_str(&call.raw);
        }
        self.agent.history.push(message("assistant", kept.trim().to_string()));
    }

    fn record_result(&mut self, _call: &cluaiz_agents::turn::ToolCall, result: &str) {
        self.agent.history.push(message("tool", result.to_owned()));
    }

    fn record_correction(&mut self, said: &str, note: &str) -> bool {
        // Roles keep alternating (some templates refuse two user messages in a row), and a
        // template drops an empty message: an answer with no text is kept as an ellipsis
        let said = said.trim();
        self.agent.history.push(message("assistant", if said.is_empty() { "…".to_owned() } else { said.to_owned() }));
        self.agent.history.push(message("user", note.to_owned()));
        true
    }

    fn prepare_final_answer(&mut self) -> bool {
        self.agent.display.emit(Event::Message(
            "Steps".into(),
            "Step or repeat limit reached: one last answer from the tool results so far, without tools.".into(),
        ));
        self.final_answer = true;
        true
    }

    fn stopped(&self) -> bool {
        let agent = &*self.agent;
        agent.display.closing()
            || agent.display.interrupted()
            || agent.tools.cancelled
            || cluaiz_core::GLOBAL_CANCEL_SIGNAL.load(std::sync::atomic::Ordering::SeqCst)
    }
}
