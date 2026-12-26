// throw.cpp: when the file $THROW_FILE says "<function> <n>", that function of llama.cpp throws at its call number n
// (0 = the next one), once, as a GPU backend does when its device is lost.
// Linux: LD_PRELOAD. Windows: stands in for llama.dll and mtmd.dll (win-proxy.py), the real ones are *_real.dll.
#include "llama.h"
#include "mtmd.h"
#include "mtmd-helper.h"
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <stdexcept>
#ifdef _WIN32
#include <windows.h>
#define EX extern "C" __declspec(dllexport) // as LLAMA_API with LLAMA_SHARED and LLAMA_BUILD
static void * find(const char * name) {
    for (auto dll : { "llama_real.dll", "mtmd_real.dll" }) { if (auto m = GetModuleHandleA(dll)) { if (auto p = GetProcAddress(m, name)) { return (void *) p; } } }
    fprintf(stderr, "THROW: %s not found\n", name); abort();
}
#else
#include <dlfcn.h>
#define EX extern "C"
static void * find(const char * name) { return dlsym(RTLD_NEXT, name); }
#endif
static char want[80] = {0};
static int left = -1;
static void maybe(const char * name) {
    if (left < 0) {
        const char * path = getenv("THROW_FILE"); FILE * f = path ? fopen(path, "r") : nullptr;
        if (!f) { return; }
        int n = 0; const int got = fscanf(f, "%79s %d", want, &n); fclose(f);
        if (got < 1 || strcmp(want, name)) { return; }
        left = n; remove(path);
    }
    if (strcmp(want, name)) { return; }
    if (left-- == 0) { fprintf(stderr, "THROW: %s\n", name); fflush(stderr); throw std::runtime_error("test: the device is lost"); }
}
#define REAL(name) static auto real = (decltype(&name)) find(#name); maybe(#name)
#if !defined(_WIN32) || defined(PROXY_LLAMA)
EX int32_t llama_decode(llama_context * c, llama_batch b) { REAL(llama_decode); return real(c, b); }
EX int32_t llama_process(llama_context * c, llama_process_type t, llama_batch_ext * b) { REAL(llama_process); return real(c, t, b); }
EX void llama_synchronize(llama_context * c) { REAL(llama_synchronize); real(c); }
EX float * llama_get_logits_ith(llama_context * c, int32_t i) { REAL(llama_get_logits_ith); return real(c, i); }
EX float * llama_get_embeddings_seq(llama_context * c, llama_seq_id s) { REAL(llama_get_embeddings_seq); return real(c, s); }
EX void llama_memory_clear(llama_memory_t m, bool d) { REAL(llama_memory_clear); real(m, d); }
#endif
#if !defined(_WIN32) || defined(PROXY_MTMD)
EX int32_t mtmd_encode_chunk(mtmd_context * c, const mtmd_input_chunk * k) { REAL(mtmd_encode_chunk); return real(c, k); }
EX int32_t mtmd_helper_eval_chunk_single(mtmd_context * a, llama_context * b, const mtmd_input_chunk * c, llama_pos d, llama_seq_id e, int32_t f, bool g, llama_pos * h) { REAL(mtmd_helper_eval_chunk_single); return real(a, b, c, d, e, f, g, h); }
EX int32_t mtmd_helper_decode_image_chunk(mtmd_context * a, llama_context * b, const mtmd_input_chunk * c, float * d, llama_pos e, llama_seq_id f, int32_t g, llama_pos * h, mtmd_helper_post_decode_callback i, void * j) { REAL(mtmd_helper_decode_image_chunk); return real(a, b, c, d, e, f, g, h, i, j); }
#endif
