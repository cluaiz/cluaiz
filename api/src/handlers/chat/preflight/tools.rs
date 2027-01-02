//! Step 3 of a chat request: the tools. The client's functions and tool_choice, the Engine's
//! own functions, tool suggestions and auto_load, the room tools may take, and the tools
//! report. Moved from `prepare` unchanged.

use super::*;

pub(super) struct ChooseToolsStep {
    pub(super) tool_choice: super::super::types::ToolChoice,
    pub(super) client_tools: Vec<String>,
    pub(super) initial_user_query: String,
    pub(super) previous_user_query: Option<String>,
    pub(super) before_tools: std::time::Instant,
    pub(super) n_ctx_limit: usize,
    pub(super) answer_reserve: usize,
    pub(super) thinks: bool,
    pub(super) open_task: Option<cluaiz_context::memory::Task>,
    pub(super) matcher_ms: f64,
    pub(super) project_read: bool,
    pub(super) memory_tools: bool,
    pub(super) remember_tool: bool,
    pub(super) extension_tools: Vec<super::super::automations::OfferedTool>,
    pub(super) agent_tool: bool,
    pub(super) api_call: bool,
    pub(super) system_tools: String,
    pub(super) template_tools: Vec<serde_json::Value>,
    pub(super) hint: String,
    pub(super) tool_load_room: Option<usize>,
    pub(super) auto_loaded: Option<cluaiz_agents::RecordedStep>,
    pub(super) tools_report: serde_json::Value,
    pub(super) after_tools: std::time::Instant,
}

pub(super) async fn choose_tools(state: &Arc<AppState>, request: &ExternalChatRequest, request_id: &str, tool_ids_to_compile: &mut Vec<String>, inline_tool_ids: &Vec<String>, dynamic_context_limit: usize, dyn_think_start: &Option<String>, augmented_messages: &Vec<super::super::types::ExternalMessage>, history_mode: context_plan::HistoryMode, ledger: &Option<cluaiz_agents::ChatLedger>, ledger_chat: &Option<String>, policy: &cluaiz_context::Policy, provider: &Option<Arc<crate::providers::ProviderRun>>, is_gguf: bool, project: &Option<super::super::project::Project>, native_tools: bool, asked_by: &Option<String>) -> Result<ChooseToolsStep, axum::response::Response> {
    if let Some(ref tools_vec) = request.tools {
        for tool_val in tools_vec {
            let tid_opt = tool_val
                .as_str()
                .or_else(|| tool_val.get("id").and_then(|v| v.as_str()))
                .or_else(|| tool_val.get("name").and_then(|v| v.as_str()));
            if let Some(tool_id) = tid_opt {
                let tid = tool_id.to_string();
                if !tool_ids_to_compile.contains(&tid) {
                    tool_ids_to_compile.push(tid.clone());
                }
                if let Some(turns_val) = tool_val.get("turns").and_then(|v| v.as_i64()) {
                    if let Some(ref sid) = request.session_id {
                        let binding = cluaiz_agents::SessionToolBinding {
                            id: tid,
                            turns: turns_val as i32,
                            inline: false,
                            pinned: false,
                            idle: 0,
                        };
                        cluaiz_agents::SessionToolManager::update_session_tools(
                            sid,
                            vec![binding],
                            vec![],
                        );
                    }
                }
            }
        }
    }

    // OpenAI `tool_choice`, passed to llama.cpp's template layer ("auto", "none", "required")
    let tool_choice = request.tool_choice_mode().map_err(|message| {
        error_response_with_param(request, request_id, message, "invalid_request_error", Some("invalid_value"), Some("tool_choice"))
    })?;
    // OpenAI function definitions: rendered for the model like any tool, run by the client. A
    // named tool_choice keeps only that function
    let client_schemas: Vec<serde_json::Value> = request
        .tools
        .iter()
        .flatten()
        .filter(|tool| {
            tool.get("type").and_then(|t| t.as_str()) == Some("function")
                && tool.get("function").is_some_and(|f| f.get("name").is_some_and(|n| n.is_string()))
        })
        .filter(|tool| tool_choice.function.as_deref().is_none_or(|name| tool["function"]["name"].as_str() == Some(name)))
        .cloned()
        .collect();
    if let (Some(name), true) = (&tool_choice.function, client_schemas.is_empty()) {
        return Err(error_response_with_param(
            request,
            request_id,
            format!("tool_choice names the function '{name}', which is not in tools"),
            "invalid_request_error",
            Some("invalid_value"),
            Some("tool_choice"),
        ));
    }
    // A custom GBNF grammar and tools cannot both shape the answer: llama-server refuses the
    // request (server-common.cpp, "Cannot use custom grammar constraints with tools.")
    let custom_grammar = request.grammar.as_deref().is_some_and(|g| !g.trim().is_empty()) && tool_choice.mode != "none";
    if custom_grammar && !client_schemas.is_empty() {
        return Err(error_response_with_param(
            request,
            request_id,
            "Cannot use custom grammar constraints with tools.".into(),
            "invalid_request_error",
            Some("invalid_value"),
            Some("grammar"),
        ));
    }
    // response_format JSON without the client's tools: the Engine's own functions are left out,
    // as for a custom grammar, so the answer keeps its schema grammar and thinking (e654894f).
    // With them in the prompt the schema could not go to the template: with callable tools it
    // stays out so calls stay possible (`native/stream.rs`, owner decision 2026-11-25)
    let answer_json = request
        .response_format
        .as_ref()
        .and_then(|format| format["type"].as_str())
        .is_some_and(|kind| kind == "json_schema" || kind == "json_object");
    let schema_alone = answer_json && client_schemas.is_empty() && tool_choice.mode != "none";
    let client_tools: Vec<String> = client_schemas
        .iter()
        .filter_map(|tool| tool["function"]["name"].as_str().map(str::to_owned))
        .collect();

    let last_message = request
        .messages
        .last()
        .map(|m| m.content.clone())
        .unwrap_or_default();
    let initial_user_query = last_message.text_content();
    // The user's previous message, for short follow-ups ("phir se", "isko chalao")
    let previous_user_query = request
        .messages
        .iter()
        .rev()
        .skip(1)
        .find(|m| m.role.eq_ignore_ascii_case("user"))
        .map(|m| m.content.text_content());
    let before_tools = std::time::Instant::now();

    // tool_choice "none" (OpenAI), a named function, a custom grammar (only the client could
    // have sent tools with it, see above), or a plain prompt: the model gets none of the
    // Engine's tools for this request (the client's own functions, `client_schemas`, are
    // added below)
    if custom_grammar && !request.plain_prompt {
        tracing::info!("📐 [ChatHandler] A custom grammar: the Engine's own functions are left out of this request so the grammar applies");
    }
    if schema_alone && !custom_grammar && !request.plain_prompt {
        tracing::info!("📐 [ChatHandler] response_format without the client's tools: the Engine's own functions are left out of this request so the schema applies");
    }
    let only_own = request.turn_tools.as_ref().is_some_and(|own| own.only);
    let tools_allowed = !request.plain_prompt && !only_own && tool_choice.mode != "none" && tool_choice.function.is_none() && !custom_grammar && !schema_alone;
    if !tools_allowed {
        tool_ids_to_compile.clear();
    }
    // Tools bound to the chat (loaded earlier, or named in the request) go in whole
    let compiled_tools =
        cluaiz_agents::ToolPromptCompiler::compile_tools(&tool_ids_to_compile).await;

    // Room for tools: what the context has left after the answer's reserve and the
    // conversation, but never less than a quarter of it (the engine drops the oldest turns
    // before it drops tools the model needs)
    let n_ctx_limit = dynamic_context_limit;
    let answer_reserve = cluaiz_core::answer_reserve(request.answer_limit().unwrap_or(n_ctx_limit), n_ctx_limit);
    let thinks = dyn_think_start.as_ref().is_some_and(|tag| !tag.is_empty());
    let reserve_tokens = if thinks { answer_reserve * 2 } else { answer_reserve };
    // Token counts from the loaded model's tokenizer (characters ÷ 3.5 when none is loaded)
    let count_tokens = |texts: &[&str]| context_plan::count(&state.host, texts);
    let conversation_texts: Vec<String> = augmented_messages.iter().map(|m| m.content.text_content()).collect();
    let count_started = std::time::Instant::now();
    let (conversation_counts, counted) =
        count_tokens(&conversation_texts.iter().map(String::as_str).collect::<Vec<_>>());
    let conversation_tokens: usize = conversation_counts.iter().sum();
    if counted {
        tracing::info!(
            "🧮 [Tokens] Conversation {} tokens ({} messages) counted in {:.2} ms",
            conversation_tokens,
            conversation_texts.len(),
            count_started.elapsed().as_secs_f64() * 1000.0
        );
    }
    let tool_tokens = n_ctx_limit
        .saturating_sub(reserve_tokens + conversation_tokens)
        .max(n_ctx_limit / 4)
        .min(n_ctx_limit.saturating_sub(reserve_tokens));
    let max_tool_chars = (tool_tokens as f64 * cluaiz_agents::tool_search::CHARS_PER_TOKEN) as usize;

    // The managed prompts of the inline tool block (`cluaiz_core::prompts`)
    let tools_header = cluaiz_core::tool_calls::tools_header();
    let tools_call_format = cluaiz_core::tool_calls::tools_call_format();
    // Tools run in the open workspace; name it so the model uses paths relative to it.
    let workspace_note = format!(
        "\n{}",
        cluaiz_core::prompts::render("tools.workspace", &[("folder", &cluaiz_agents::ToolsEngine::workspace_dir().display().to_string())])
    );

    // Suggestions (cards and titles) for tools that are installed but not loaded. The model
    // loads one with load_tool when it needs it; nothing goes in whole on its own.
    let discovery = tools_allowed && request.tool_search != Some(false);
    // The prompt leaves earlier messages of the chat out (adaptive / none)
    let history_hidden = history_mode != context_plan::HistoryMode::Recent && request.messages.len() > 1;
    // An open task (work that changed something over several turns, or one the model keeps):
    // looked up only when this chat's tools changed something
    let changed_something = ledger.as_ref().is_some_and(|saved| {
        saved.turns.iter().flat_map(|t| &t.steps).any(|step| {
            let name = step.name.to_lowercase();
            ["write", "edit", "create", "move", "delete", "execute", "run"].iter().any(|w| name.contains(w))
        })
    });
    let open_task = if tools_allowed && (changed_something || history_hidden) {
        ledger_chat.as_deref().and_then(super::super::recall::open_task)
    } else {
        None
    };
    let mut hint_lines = String::new();
    let mut offer_meta_tools = false;
    let mut suggested = serde_json::Value::Array(Vec::new());
    let mut search_offered = false;
    let mut auto_pick: Option<String> = None;
    // The catalog snapshot and the matcher (plan P1 gate: under 2 ms)
    let mut matcher_ms = 0.0_f64;
    if discovery {
        let mut exclude = tool_ids_to_compile.clone();
        exclude.extend(inline_tool_ids.iter().cloned());
        if let Some(ref sid) = request.session_id {
            exclude.extend(cluaiz_agents::SessionToolManager::suppressed_tool_ids(sid));
        }
        let matcher_started = std::time::Instant::now();
        let catalog = cluaiz_agents::ToolSearch::catalog(&exclude);
        let candidates = cluaiz_agents::ToolSearch::suggest(&catalog, &initial_user_query, previous_user_query.as_deref());
        matcher_ms = matcher_started.elapsed().as_secs_f64() * 1000.0;
        if !candidates.is_empty() {
            tracing::info!(
                "🧰 [Tools] Suggested: {}",
                candidates
                    .iter()
                    .map(|c| format!("{} {:?} {:?}", c.id, c.level, c.matched))
                    .collect::<Vec<_>>()
                    .join("; ")
            );
            hint_lines = cluaiz_agents::ToolSearch::hint_lines(&catalog, &candidates);
            suggested = cluaiz_agents::ToolSearch::candidates_json(&catalog, &candidates);
            if policy.auto_load == "on" && !request.preview {
                auto_pick = cluaiz_agents::ToolSearch::auto_load_pick(&candidates).map(|c| c.id.clone());
            }
            // mcp_prewarm: the MCP server of the first card starts now, while the model reads
            // the prompt, so a load_tool that follows does not wait for it
            if policy.mcp_prewarm == "on" && !request.preview {
                let first_card = candidates.iter().find(|c| c.level == cluaiz_agents::tool_search::Level::Card);
                if let Some(entry) = first_card.and_then(|c| catalog.iter().find(|e| e.id == c.id)).filter(|e| e.category == "mcp") {
                    if let Ok(Some(tool)) = cluaiz_agents::ToolsEngine::get_tool(&entry.id) {
                        let (id, dir) = (entry.id.clone(), std::path::PathBuf::from(tool.local_dir));
                        tokio::spawn(async move {
                            let started = std::time::Instant::now();
                            match cluaiz_agents::McpClient::list_tools(&dir).await {
                                Ok(tools) => tracing::info!("🔥 [Tools] Prewarmed MCP '{}' ({} functions) in {} ms", id, tools.len(), started.elapsed().as_millis()),
                                Err(e) => tracing::warn!("⚠️ [Tools] Prewarm of MCP '{}' failed: {}", id, e),
                            }
                        });
                    }
                }
            }
        } else if tool_ids_to_compile.is_empty()
            && !catalog.is_empty()
            && cluaiz_agents::tool_search::is_actionable(&initial_user_query)
        {
            hint_lines = format!("{}\n", cluaiz_core::prompts::text("tools.hint_find"));
            search_offered = true;
        }
        // From a chat's first message on while any tool is installed, whatever the message
        // says: the tool list is in the system prompt, and a list that changes at the second
        // message makes the model process the whole prompt again
        offer_meta_tools = !hint_lines.is_empty()
            || !tool_ids_to_compile.is_empty()
            || !inline_tool_ids.is_empty()
            || !catalog.is_empty()
            || !exclude.is_empty();
    }
    // Earlier messages not shown (adaptive / none): the model can look them up, also when
    // tool suggestions are off. Otherwise the memory functions only come along when tools are
    // in the prompt anyway: on a plain message ("tell me a story") a small model took them as
    // all it can do and refused. No words of the message decide it.
    let tool_meta = offer_meta_tools;
    // A small model (under 2B weights, `tool_budget`): only the client's own tools, the bound
    // ones and tool search; the Engine's other functions below are left out (run 77)
    let model_params = if tools_allowed && provider.is_none() && is_gguf {
        state.host.model_description().await.map(|d| d.n_params)
    } else {
        None
    };
    let lean_tools = super::super::tool_budget::lean(&policy.small_model_tools, model_params);
    let mut left_out: Vec<serde_json::Value> = Vec::new();
    // read_item, when the project has items the system prompt only lists; the memory functions
    // come along with it, as with any tool in the prompt
    let read_item_schema = project.as_ref().filter(|p| tools_allowed && p.has_unread()).and_then(|p| p.workspace.read_item_schema());
    // What the memory functions would come along with, before a small model leaves read_item out
    let read_item_wanted = read_item_schema.is_some();
    let read_item_schema = if lean_tools {
        left_out.extend(read_item_schema);
        None
    } else {
        read_item_schema
    };
    let project_read = read_item_schema.is_some();
    if project_read {
        offer_meta_tools = true;
    }
    let memory_room = tools_allowed && ledger_chat.is_some() && (history_hidden || tool_meta || read_item_wanted);
    // recall / open_memory, also for other chats when cross_chat is not deny
    let memory_tools = memory_room && (history_hidden || policy.cross_chat != "deny");
    // remember, in every chat the Engine keeps when notes are on (without it a model told
    // "remember this" answers "noted" and nothing is kept); the model decides when to call it
    let remember_tool = tools_allowed && ledger_chat.is_some() && policy.notes != "off";
    let task_tool = open_task.is_some() && ledger_chat.is_some() && tools_allowed;
    if lean_tools {
        if memory_tools {
            left_out.extend(super::super::recall::memory_schemas());
        }
        if remember_tool {
            left_out.push(super::super::recall::remember_schema());
            if policy.notes_change != "off" {
                left_out.push(super::super::recall::forget_schema());
            }
        }
        if task_tool {
            left_out.push(super::super::recall::task_schema());
        }
    }
    let memory_tools = memory_tools && !lean_tools;
    let remember_tool = remember_tool && !lean_tools;
    let task_tool = task_tool && !lean_tools;
    if memory_tools {
        if hint_lines.is_empty() && history_hidden {
            hint_lines = format!("{}\n", cluaiz_core::prompts::text("chat.recall_hint"));
        }
        offer_meta_tools = true;
    }
    let mut meta_schemas = if tool_meta { cluaiz_agents::ToolSearch::meta_schemas() } else { Vec::new() };
    meta_schemas.extend(read_item_schema);
    if memory_tools {
        meta_schemas.extend(super::super::recall::memory_schemas());
    }
    if remember_tool {
        meta_schemas.push(super::super::recall::remember_schema());
        if policy.notes_change != "off" {
            meta_schemas.push(super::super::recall::forget_schema());
        }
        offer_meta_tools = true;
        // Also beside a suggested tool: without this line a model only says that it noted something
        hint_lines.push_str(&format!("{}\n", cluaiz_core::prompts::text("chat.remember_hint")));
    }
    // task_update while a task is open
    if task_tool {
        meta_schemas.push(super::super::recall::task_schema());
        offer_meta_tools = true;
        if hint_lines.is_empty() {
            hint_lines = format!("{}\n", cluaiz_core::prompts::text("chat.task_hint"));
        }
    }

    // Saved automations that fit the message, offered as tools, and the ones offered earlier in this
    // chat (they stay, so the tool list in the prompt stays the same)
    let mut extension_tools = Vec::new();
    if tools_allowed && !lean_tools {
        let earlier = ledger.as_ref().map(|saved| saved.offered_automations.clone()).unwrap_or_default();
        let (offered, schemas) = super::super::automations::offer(state, asked_by.as_deref(), &initial_user_query, previous_user_query.as_deref(), &earlier).await;
        if !offered.is_empty() {
            tracing::info!("🧩 [Automations] offered for this message: {:?}", offered.iter().map(|o| o.tool.as_str()).collect::<Vec<_>>());
            if let Some(line) = super::super::automations::hint(&offered) {
                hint_lines.push_str(&format!("{}\n", line));
            }
            meta_schemas.extend(schemas);
            offer_meta_tools = true;
            extension_tools = offered;
        }
    }

    // agent_run, when the chat's session has agents (`agents.set`)
    let mut agent_tool = false;
    if tools_allowed && !lean_tools {
        if let Some(schema) = ledger_chat.as_deref().map(|chat| super::super::agent_tool::schema(chat, project.as_ref().map_or(&[][..], |project| &project.workspace.agents))).transpose().map_err(|error| error_response(request, request_id, format!("The agent store could not be read: {error}"), "server_error", Some("agents_unavailable")))?.flatten() {
            meta_schemas.push(schema);
            offer_meta_tools = true;
            agent_tool = true;
        }
    }

    // http_request for the project's saved APIs, when the plugin of that function is not installed
    let mut api_call = false;
    if tools_allowed && !lean_tools && !cluaiz_agents::ToolSearch::is_installed_tool_id("http-request") {
        if let Some(schema) = project.as_ref().and_then(|p| p.workspace.sources.call_schema()) {
            meta_schemas.push(schema);
            offer_meta_tools = true;
            api_call = true;
        }
    }

    if project_read && hint_lines.is_empty() {
        hint_lines = project.as_ref().map(|p| p.read_hint()).unwrap_or_default();
    }

    // Bound tools: whole schemas and whole skill instructions, or left out; never cut. With
    // native tool calls the schemas go to the template (`tools` in the envelope) instead.
    let mut system_tools = String::new();
    let mut template_tools: Vec<serde_json::Value> = Vec::new();
    if !compiled_tools.tools_xml.is_empty() || !compiled_tools.skill_instructions.is_empty() {
        let meta_chars: usize = meta_schemas.iter().map(|m| m.to_string().len() + 1).sum();
        let tools_budget = max_tool_chars.saturating_sub(
            tools_header.len() + tools_call_format.len() + workspace_note.len() + meta_chars,
        );
        let matched_skills = project
            .as_ref()
            .map(|p| p.workspace.matched_skills(&initial_user_query, previous_user_query.as_deref()))
            .unwrap_or_default();
        let (mut kept_schemas, dropped_tools) =
            compiled_tools.schemas_for(tools_budget, &initial_user_query, &matched_skills);
        if !dropped_tools.is_empty() {
            tracing::warn!(
                "⚠️ [ChatHandler] Tool list exceeds the prompt budget ({} chars); left out: {:?}",
                tools_budget, dropped_tools
            );
        }
        if native_tools {
            system_tools = workspace_note.trim_start().to_string();
            template_tools = kept_schemas;
        } else {
            kept_schemas.extend(meta_schemas.iter().cloned());
            let tools_xml = cluaiz_agents::prompt_compiler::tools_block(&kept_schemas);
            if !tools_xml.is_empty() {
                system_tools = format!("{tools_header}{tools_xml}{tools_call_format}{workspace_note}");
            }
        }
        let instructions = &compiled_tools.skill_instructions;
        if !instructions.is_empty() {
            if system_tools.len() + instructions.len() + 7 <= max_tool_chars {
                system_tools = [system_tools, instructions.clone()]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n\n---\n\n");
            } else {
                tracing::warn!(
                    "⚠️ [ChatHandler] Skill instructions ({} chars) do not fit the {} chars left for tools; left out whole",
                    instructions.len(),
                    max_tool_chars.saturating_sub(system_tools.len())
                );
            }
        }
    }

    // Native tool calls: every function the model may call this turn goes to the template:
    // bound tools, tools loaded earlier in the chat, and the Engine's own functions (load_tool,
    // recall, …), so the model calls all of them in its own format
    if native_tools && tools_allowed {
        if !inline_tool_ids.is_empty() {
            let loaded = cluaiz_agents::ToolPromptCompiler::compile_tools(&inline_tool_ids).await;
            template_tools.extend(loaded.function_schemas);
        }
        if offer_meta_tools {
            template_tools.extend(meta_schemas.iter().cloned());
        }
        template_tools = super::super::tool_turns::unique_functions(template_tools);
        if system_tools.is_empty() && !template_tools.is_empty() {
            system_tools = workspace_note.trim_start().to_string();
        }
    }

    // The client's functions, and the ones Engine code gave this turn (`turn_tools`)
    let mut given_schemas = client_schemas;
    if let Some(own) = request.turn_tools.as_ref().filter(|_| tool_choice.mode != "none") {
        given_schemas.extend(own.schemas.iter().cloned());
    }
    if !given_schemas.is_empty() {
        if native_tools {
            template_tools.extend(given_schemas.iter().cloned());
            template_tools = super::super::tool_turns::unique_functions(template_tools);
        } else {
            let block = cluaiz_core::tool_calls::inline_tools(&given_schemas);
            system_tools = [system_tools, block]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
        }
    }

    // The hint goes into the current user message (not the system prompt), so the system
    // prompt and the earlier turns stay the same for the KV cache
    let mut hint = String::new();
    if !hint_lines.is_empty() {
        hint.push_str("<tools_hint>\n");
        hint.push_str(&hint_lines);
        if system_tools.is_empty() {
            hint.push_str(&cluaiz_core::prompts::render(
                "tools.call_format_hint",
                &[("tools", cluaiz_agents::prompt_compiler::tools_block(&meta_schemas).as_str()), ("workspace", workspace_note.trim_start())],
            ));
            hint.push('\n');
        }
        hint.push_str("</tools_hint>");
    }
    let tool_load_room = offer_meta_tools.then(|| max_tool_chars.saturating_sub(system_tools.len() + hint.len()));
    // auto_load: the one clear tool is loaded now, as if the model had called load_tool
    let mut auto_loaded = None;
    if let (Some(id), Some(room)) = (&auto_pick, tool_load_room) {
        let loaded = cluaiz_agents::ToolSearch::load(id, &[], &initial_user_query, room).await;
        if let Some(tool_id) = &loaded.loaded {
            tracing::info!("📦 [Tools] auto_load(\"{}\") before the model answers", tool_id);
            if let Some(ref sid) = request.session_id {
                cluaiz_agents::SessionToolManager::update_session_tools(
                    sid,
                    vec![cluaiz_agents::SessionToolBinding { id: tool_id.clone(), turns: -1, inline: true, pinned: false, idle: 0 }],
                    Vec::new(),
                );
            }
            if !template_tools.is_empty() {
                let schemas = cluaiz_agents::ToolPromptCompiler::compile_tools(std::slice::from_ref(tool_id)).await.function_schemas;
                template_tools = super::super::tool_turns::unique_functions([template_tools, schemas].concat());
            }
            let call = json!({ "name": cluaiz_agents::LOAD_TOOL_NAME, "arguments": { "id": tool_id } });
            auto_loaded = Some(cluaiz_agents::RecordedStep {
                call_xml: format!("<tool_call>\n{}\n</tool_call>", call),
                name: cluaiz_agents::LOAD_TOOL_NAME.to_string(),
                result: loaded.text,
            });
        }
    }
    let left_out = super::super::tool_budget::function_names(&left_out);
    if lean_tools {
        tracing::info!(
            "🪶 [Tools] Small model ({} weights, under {}): only the client's tools, bound tools and tool search; left out: {:?} (context_policy small_model_tools: \"full\" keeps them)",
            model_params.unwrap_or_default(),
            super::super::tool_budget::SMALL_MODEL_PARAMS,
            left_out
        );
    }
    let tokens = cluaiz_agents::tool_search::tokens;
    let template_tools_text = template_tools.iter().map(|t| t.to_string()).collect::<Vec<_>>().join("\n");
    let (part_tokens, _) = count_tokens(&[&hint, &system_tools, &template_tools_text]);
    let tools_report = json!({
        "suggested": suggested,
        "search_offered": search_offered,
        "loaded_in_chat": inline_tool_ids.clone(),
        "bound": tool_ids_to_compile.clone(),
        "meta_tools": offer_meta_tools,
        "small_model": super::super::tool_budget::report(&policy.small_model_tools, model_params, lean_tools, &left_out),
        "auto_loaded": auto_loaded.as_ref().and(auto_pick.clone()),
        "hint_tokens": part_tokens[0],
        "system_tools_tokens": part_tokens[1],
        // Native tool calls: the schemas the template renders (counted as JSON)
        "format": if template_tools.is_empty() { "inline" } else { "native" },
        "template_tools_tokens": part_tokens[2],
        "conversation_tokens": conversation_tokens,
        "load_room_tokens": tool_load_room.map(tokens),
        "token_counts": if counted { "tokenizer" } else { "estimated from characters" },
        "estimate": "load costs and load room are estimated from characters"
    });
    let after_tools = std::time::Instant::now();
    Ok(ChooseToolsStep { tool_choice, client_tools, initial_user_query, previous_user_query, before_tools, n_ctx_limit, answer_reserve, thinks, open_task, matcher_ms, project_read, memory_tools, remember_tool, extension_tools, agent_tool, api_call, system_tools, template_tools, hint, tool_load_room, auto_loaded, tools_report, after_tools })
}
