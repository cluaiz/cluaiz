// C ABI only: llama.cpp's sampler calls with their exceptions kept on the C++ side. A grammar throws when
// it is given a token it does not take (llama_grammar_accept_token); an exception that reaches Rust ends the
// whole process, so here it becomes an error the request returns. No sampling logic lives here.
#include "common.h"
#include "llama.h"

#include <algorithm>
#include <cstring>
#include <exception>

namespace {

void write_error(char * out, size_t size, const char * message) {
    if (out && size > 0) {
        const size_t n = std::min(size - 1, std::strlen(message));
        std::memcpy(out, message, n);
        out[n] = '\0';
    }
}

template <typename F>
bool guarded(char * error, size_t size, F && call) noexcept {
    try {
        call();
        return true;
    } catch (const std::exception & e) {
        write_error(error, size, e.what());
    } catch (...) {
        write_error(error, size, "unknown exception");
    }
    return false;
}

}  // namespace

extern "C" bool cluaiz_sampler_apply(llama_sampler * smpl, llama_token_data_array * cur_p, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { llama_sampler_apply(smpl, cur_p); });
}

extern "C" bool cluaiz_sampler_accept(llama_sampler * smpl, llama_token token, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { llama_sampler_accept(smpl, token); });
}

extern "C" bool cluaiz_sampler_sample(llama_sampler * smpl, llama_context * ctx, int32_t idx, llama_token * token, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *token = llama_sampler_sample(smpl, ctx, idx); });
}

// Whether `grammar`, as it stands now, takes all of `text`: tried on a copy, the grammar itself does not move
extern "C" bool cluaiz_sampler_takes(const llama_sampler * grammar, const llama_vocab * vocab, const char * text) noexcept {
    llama_sampler * copy = nullptr;
    const bool taken = guarded(nullptr, 0, [&] {
        copy = llama_sampler_clone(grammar);
        for (const auto token : common_tokenize(vocab, text, false, true)) {
            llama_sampler_accept(copy, token);
        }
    });
    if (copy) {
        llama_sampler_free(copy);
    }
    return taken;
}
