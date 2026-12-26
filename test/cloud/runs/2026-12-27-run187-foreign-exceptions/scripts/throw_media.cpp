// throw_media.cpp: LD_PRELOAD. When the file $THROW_FILE exists, the function it names throws at its next call, as a
// GPU backend does when its device is lost. "llama_process_in_media" throws from the decode inside mtmd's helpers.
// g++ -shared -fPIC -I<llama.cpp>/include -I<llama.cpp>/ggml/include -I<llama.cpp>/tools/mtmd
#include "mtmd.h"
#include "mtmd-helper.h"
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <dlfcn.h>
#include <stdexcept>
static thread_local int in_media = 0;
struct media { media() { in_media++; } ~media() { in_media--; } };
static void maybe(const char * name) {
    const char * path = getenv("THROW_FILE"); char want[80] = {0};
    FILE * f = path ? fopen(path, "r") : nullptr;
    if (!f) { return; }
    const int n = fscanf(f, "%79s", want); fclose(f);
    if (n == 1 && !strcmp(want, name)) { remove(path); fprintf(stderr, "THROW: %s\n", name); throw std::runtime_error("test: the device is lost"); }
}
#define REAL(name) static auto real = (decltype(&name)) dlsym(RTLD_NEXT, #name)
extern "C" int32_t llama_process(llama_context * ctx, llama_process_type type, llama_batch_ext * batch) { REAL(llama_process); if (in_media) { maybe("llama_process_in_media"); } return real(ctx, type, batch); }
extern "C" int32_t mtmd_encode_chunk(mtmd_context * ctx, const mtmd_input_chunk * chunk) { REAL(mtmd_encode_chunk); maybe("mtmd_encode_chunk"); return real(ctx, chunk); }
extern "C" int32_t mtmd_helper_eval_chunk_single(mtmd_context * a, llama_context * b, const mtmd_input_chunk * c, llama_pos d, llama_seq_id e, int32_t f, bool g, llama_pos * h) { REAL(mtmd_helper_eval_chunk_single); media m; maybe("mtmd_helper_eval_chunk_single"); return real(a, b, c, d, e, f, g, h); }
extern "C" int32_t mtmd_helper_decode_image_chunk(mtmd_context * a, llama_context * b, const mtmd_input_chunk * c, float * d, llama_pos e, llama_seq_id f, int32_t g, llama_pos * h, mtmd_helper_post_decode_callback i, void * j) { REAL(mtmd_helper_decode_image_chunk); media m; maybe("mtmd_helper_decode_image_chunk"); return real(a, b, c, d, e, f, g, h, i, j); }
