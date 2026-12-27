// C ABI only: llama.cpp's decode, encode and the calls that wait for their work, with their exceptions kept on
// the C++ side. A GPU backend throws from inside a decode (Vulkan: a lost device, no memory left for a
// submission), and as a decode only hands its work to the GPU, just as well from the call that waits for it.
#include "guard.h"
#include "llama.h"

// false: `error` says what was thrown; `code` is llama.cpp's own answer otherwise
extern "C" bool cluaiz_decode(llama_context * ctx, llama_batch batch, bool encode, int32_t * code, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *code = encode ? llama_encode(ctx, batch) : llama_decode(ctx, batch); });
}

// Frees the context after a wait for its last work. llama.cpp waits in its destructor too, and an exception that
// leaves a destructor ends the process before any catch. false: the wait threw, and the context stays in memory,
// because its device would throw again.
extern "C" bool cluaiz_free(llama_context * ctx, char * error, size_t size) noexcept {
    return guarded(error, size, [&] {
        llama_synchronize(ctx);
        llama_free(ctx);
    });
}

extern "C" bool cluaiz_synchronize(llama_context * ctx, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { llama_synchronize(ctx); });
}

// The results of the last decode; each of these waits for it first
extern "C" bool cluaiz_logits_ith(llama_context * ctx, int32_t i, float ** out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = llama_get_logits_ith(ctx, i); });
}

extern "C" bool cluaiz_embeddings_ith(llama_context * ctx, int32_t i, float ** out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = llama_get_embeddings_ith(ctx, i); });
}

extern "C" bool cluaiz_embeddings_seq(llama_context * ctx, llama_seq_id seq_id, float ** out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = llama_get_embeddings_seq(ctx, seq_id); });
}

// The cells are empty also when it threw: llama.cpp frees them before it writes to the device (`data`)
extern "C" bool cluaiz_memory_clear(llama_memory_t mem, bool data, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { llama_memory_clear(mem, data); });
}

// The state of a context or of one sequence, to and from a file or memory. llama.cpp catches what goes wrong while it
// copies, but it waits for the last decode before that, outside its own try. `out` is llama.cpp's own answer.
extern "C" bool cluaiz_state_save_file(llama_context * ctx, const char * path, const llama_token * tokens, size_t n_tokens, bool * out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = llama_state_save_file(ctx, path, tokens, n_tokens); });
}

extern "C" bool cluaiz_state_load_file(llama_context * ctx, const char * path, llama_token * tokens, size_t capacity, size_t * n_tokens, bool * out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = llama_state_load_file(ctx, path, tokens, capacity, n_tokens); });
}

extern "C" bool cluaiz_state_seq_save_file(llama_context * ctx, const char * path, llama_seq_id seq_id, const llama_token * tokens, size_t n_tokens, size_t * out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = llama_state_seq_save_file(ctx, path, seq_id, tokens, n_tokens); });
}

extern "C" bool cluaiz_state_seq_load_file(llama_context * ctx, const char * path, llama_seq_id seq_id, llama_token * tokens, size_t capacity, size_t * n_tokens, size_t * out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = llama_state_seq_load_file(ctx, path, seq_id, tokens, capacity, n_tokens); });
}

extern "C" bool cluaiz_state_seq_get_size(llama_context * ctx, llama_seq_id seq_id, llama_state_seq_flags flags, size_t * out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = llama_state_seq_get_size_ext(ctx, seq_id, flags); });
}

extern "C" bool cluaiz_state_seq_get_data(llama_context * ctx, uint8_t * data, size_t n_bytes, llama_seq_id seq_id, llama_state_seq_flags flags, size_t * out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = llama_state_seq_get_data_ext(ctx, data, n_bytes, seq_id, flags); });
}

extern "C" bool cluaiz_state_seq_set_data(llama_context * ctx, const uint8_t * data, size_t n_bytes, llama_seq_id seq_id, llama_state_seq_flags flags, size_t * out, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *out = llama_state_seq_set_data_ext(ctx, data, n_bytes, seq_id, flags); });
}
