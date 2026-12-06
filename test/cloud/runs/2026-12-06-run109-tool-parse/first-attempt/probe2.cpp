#include "llama.h"
#include "chat.h"
#include "common.h"
#include <cstdio>
#include <cstring>
extern "C" {
void * cluaiz_chat_templates_init(const llama_model *, const char *);
char * cluaiz_chat_apply(const void *, const char *);
void * cluaiz_chat_parser_init(const void *, const char *);
char * cluaiz_chat_parse(const void *, const char *, const int32_t *, const uint32_t *, size_t, bool);
}
int main(int argc, char ** argv) {
    llama_backend_init();
    auto mp = llama_model_default_params(); mp.vocab_only = true;
    llama_model * model = llama_model_load_from_file(argv[1], mp);
    const llama_vocab * vocab = llama_model_get_vocab(model);
    void * t = cluaiz_chat_templates_init(model, nullptr);
    const char * req = R"({"messages":[{"role":"user","content":"What is the weather in Paris right now? Use the tool."}],"tools":[{"type":"function","function":{"name":"get_weather","description":"Weather of a city","parameters":{"type":"object","properties":{"city":{"type":"string"}},"required":["city"]}}}],"enable_thinking":false,"tool_choice":"required"})";
    char * apply = cluaiz_chat_apply(t, req);
    void * p = cluaiz_chat_parser_init(t, apply);
    const std::string out = "<tool_call>\n<function=get_weather>\n<parameter=city>\nParis\n</parameter>\n</function>\n</tool_call>";
    auto toks = common_tokenize(vocab, out, false, true);
    std::vector<uint32_t> lens; for (auto tk : toks) lens.push_back(common_token_to_piece(vocab, tk, true).size());
    for (auto tk:toks) printf("%d,",tk); printf("\n");
    { std::vector<int32_t> et={248058,198,27,1628,27362,67017,29,198,27,15704,28,8656,29,198,57590,198,510,15704,29,198,510,1628,29,198,248059}; std::vector<uint32_t> el={11,1,1,8,4,8,1,1,1,9,1,4,1,1,5,1,2,9,1,1,2,8,1,1,12}; printf("engine spans: %s\n", cluaiz_chat_parse(p,out.c_str(),et.data(),el.data(),et.size(),false)); }
    { std::string acc; std::vector<int32_t> tk; std::vector<uint32_t> ln; for (size_t i=0;i<toks.size();i++){ acc+=common_token_to_piece(vocab,toks[i],true); tk.push_back(toks[i]); ln.push_back(lens[i]); char*r=cluaiz_chat_parse(p,acc.c_str(),tk.data(),ln.data(),tk.size(),true); if(i<2) printf("partial %zu: %s\n",i,r);} printf("after partials: %s\n", cluaiz_chat_parse(p,out.c_str(),toks.data(),lens.data(),toks.size(),false)); }
    printf("spans: %s\n", cluaiz_chat_parse(p, out.c_str(), toks.data(), lens.data(), toks.size(), false));
    printf("text : %s\n", cluaiz_chat_parse(p, out.c_str(), nullptr, nullptr, 0, false));
    std::string a(apply); printf("apply head: %.300s\n", a.substr(0, 300).c_str());
}
