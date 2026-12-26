// C ABI only: llama.cpp's decode, encode and the calls that wait for their work, with their exceptions kept on
// the C++ side. A GPU backend throws from inside a decode (Vulkan: a lost device, no memory left for a
// submission), and as a decode only hands its work to the GPU, just as well from the call that waits for it.
#include "guard.h"
#include "llama.h"

// false: `error` says what was thrown; `code` is llama.cpp's own answer otherwise
extern "C" bool cluaiz_decode(llama_context * ctx, llama_batch batch, bool encode, int32_t * code, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *code = encode ? llama_encode(ctx, batch) : llama_decode(ctx, batch); });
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
