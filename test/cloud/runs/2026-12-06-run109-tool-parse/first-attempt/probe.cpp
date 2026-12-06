// Run 109 probe: parse one Qwen3.5 tool call the Engine's way (templates_apply + common_chat_parse) and
// llama-server's way (common_chat_session), same model, same request, same tokens.
#include "chat.h"
#include "common.h"
#include "llama.h"
#include <cstdio>
int main(int argc, char ** argv) {
    llama_backend_init();
    auto mp = llama_model_default_params(); mp.vocab_only = true;
    llama_model * model = llama_model_load_from_file(argv[1], mp);
    const llama_vocab * vocab = llama_model_get_vocab(model);
    auto tmpls = common_chat_templates_init(model, "");
    common_chat_templates_inputs in;
    in.messages = common_chat_msgs_parse_oaicompat(common_json::parse(R"([{"role":"user","content":"What is the weather in Paris?"}])"));
    in.tools = common_chat_tools_parse_oaicompat(common_json::parse(R"([{"type":"function","function":{"name":"get_weather","description":"Weather of a city","parameters":{"type":"object","properties":{"city":{"type":"string"}},"required":["city"]}}}])"));
    in.tool_choice = common_chat_tool_choice_parse_oaicompat(common_json(argc > 2 ? argv[2] : "required"), in.tools);
    in.enable_thinking = argc > 3;
    in.add_generation_prompt = true;
    in.parallel_tool_calls = false;
    in.reasoning_format = COMMON_REASONING_FORMAT_DEEPSEEK;
    const std::string out = "<tool_call>\n<function=get_weather>\n<parameter=city>\nParis\n</parameter>\n</function>\n</tool_call>";
    auto gen = common_chat_input_tokenize(vocab, out);
    // Engine way
    auto params = common_chat_templates_apply(tmpls.get(), in);
    common_chat_parser_params pp;
    pp.format = params.format; pp.generation_prompt = common_chat_input_tokenize(vocab, params.generation_prompt); pp.parser = params.parser;
    auto m1 = common_chat_parse(gen, false, pp);
    printf("engine way: format=%s calls=%zu content=[%s] genprompt=[%s]\n", common_chat_format_name(params.format), m1.tool_calls.size(), m1.content.c_str(), params.generation_prompt.c_str());
    { auto up = std::make_unique<common_chat_parser_params>(pp); common_chat_parser_params cp; cp = *up; auto mc = common_chat_parse(gen, false, cp); printf("copied params: calls=%zu content=[%s]\n", mc.tool_calls.size(), mc.content.c_str()); }
    { common_chat_parser_params cp; cp.format=pp.format; cp.generation_prompt=common_chat_input(params.generation_prompt); cp.parser=pp.parser; auto mt = common_chat_parse(gen,false,cp); printf("text genprompt: calls=%zu\n", mt.tool_calls.size()); }
    // server way
    common_chat_session s(tmpls.get(), vocab, in, {});
    auto m2 = s.finish(gen);
    printf("server way: calls=%zu content=[%s]\n", m2.tool_calls.size(), m2.content.c_str());
    // engine way without the parallel_tool_calls/reasoning settings
    common_chat_templates_inputs in2 = in; in2.parallel_tool_calls = true; in2.reasoning_format = COMMON_REASONING_FORMAT_NONE;
    auto p3 = common_chat_templates_apply(tmpls.get(), in2);
    common_chat_parser_params pp3; pp3.format = p3.format; pp3.generation_prompt = common_chat_input_tokenize(vocab, p3.generation_prompt); pp3.parser = p3.parser;
    auto m3 = common_chat_parse(gen, false, pp3);
    printf("engine way, defaults: calls=%zu\n", m3.tool_calls.size());
    return 0;
}
