// C ABI only: llama.cpp's decode and encode with their exceptions kept on the C++ side. A GPU backend throws
// from inside a decode (Vulkan: a lost device, no memory left for a submission).
#include "guard.h"
#include "llama.h"

// false: `error` says what was thrown; `code` is llama.cpp's own answer otherwise
extern "C" bool cluaiz_decode(llama_context * ctx, llama_batch batch, bool encode, int32_t * code, char * error, size_t size) noexcept {
    return guarded(error, size, [&] { *code = encode ? llama_encode(ctx, batch) : llama_decode(ctx, batch); });
}
