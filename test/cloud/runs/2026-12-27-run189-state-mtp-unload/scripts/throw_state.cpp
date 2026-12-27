// throw_state.cpp (Linux, LD_PRELOAD): makes llama.cpp throw as a GPU backend does when its device is lost.
// The file $THROW_FILE says what: "<function> <n>" throws once at the function's call number n (0 = the next one);
// "in:<function> 0" throws once from the wait for the device (ggml_backend_sched_synchronize) inside that function;
// "wait 0" throws at every wait while the file is there. What was thrown goes to $THROW_FILE.done.
#include "llama.h"
#include "ggml-backend.h"
#include "speculative.h"
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <stdexcept>
#include <dlfcn.h>
static thread_local const char * inside = "";
static int seen = 0;
static bool wants(const char * name, const char * prefix) {
    const char * path = getenv("THROW_FILE"); FILE * f = path ? fopen(path, "r") : nullptr;
    if (!f) { return false; }
    char want[96] = {0}; int n = 0; const int got = fscanf(f, "%95s %d", want, &n); fclose(f);
    const size_t p = strlen(prefix);
    if (got < 1 || strncmp(want, prefix, p) || strcmp(want + p, name)) { return false; }
    if (seen++ < n) { return false; }
    seen = 0; return true;
}
[[noreturn]] static void fail(const char * what, bool once) {
    char done[512]; snprintf(done, sizeof done, "%s.done", getenv("THROW_FILE"));
    if (FILE * f = fopen(done, "a")) { fprintf(f, "%s\n", what); fclose(f); }
    if (once) { remove(getenv("THROW_FILE")); }
    fprintf(stderr, "THROW: %s\n", what); fflush(stderr); throw std::runtime_error("test: the device is lost");
}
struct Inside { const char * before; Inside(const char * n) : before(inside) { inside = n; } ~Inside() { inside = before; } };
#define FIND(name) static auto real = (decltype(&name)) dlsym(RTLD_NEXT, #name)
#define DIRECT(name) if (wants(name, "")) { fail(name, true); }
extern "C" void ggml_backend_sched_synchronize(ggml_backend_sched_t s) {
    FIND(ggml_backend_sched_synchronize);
    if (wants("wait", "")) { fail("wait", false); }
    if (*inside && wants(inside, "in:")) { fail(inside, true); }
    real(s);
}
#define STATE(ret, name, args, call) extern "C" ret name args { FIND(name); Inside here(#name); DIRECT(#name); return real call; }
STATE(size_t, llama_state_seq_get_size_ext, (llama_context * c, llama_seq_id s, llama_state_seq_flags f), (c, s, f))
STATE(size_t, llama_state_seq_get_data_ext, (llama_context * c, uint8_t * d, size_t n, llama_seq_id s, llama_state_seq_flags f), (c, d, n, s, f))
STATE(size_t, llama_state_seq_set_data_ext, (llama_context * c, const uint8_t * d, size_t n, llama_seq_id s, llama_state_seq_flags f), (c, d, n, s, f))
STATE(size_t, llama_state_seq_save_file, (llama_context * c, const char * p, llama_seq_id s, const llama_token * t, size_t n), (c, p, s, t, n))
STATE(size_t, llama_state_seq_load_file, (llama_context * c, const char * p, llama_seq_id s, llama_token * t, size_t n, size_t * o), (c, p, s, t, n, o))
// The MTP drafter: C++ names of libllama-common
#define MTP(ret, name, sym, args, call) ret name args { static auto real = (ret (*) args) dlsym(RTLD_NEXT, sym); DIRECT(#name); return real call; }
MTP(void, common_speculative_begin, "_Z24common_speculative_beginP18common_speculativeiRKSt6vectorIiSaIiEE", (common_speculative * s, llama_seq_id i, const llama_tokens & p), (s, i, p))
MTP(void, common_speculative_draft, "_Z24common_speculative_draftP18common_speculative", (common_speculative * s), (s))
MTP(void, common_speculative_accept, "_Z25common_speculative_acceptP18common_speculativeit", (common_speculative * s, llama_seq_id i, uint16_t n), (s, i, n))
MTP(bool, common_speculative_process, "_Z26common_speculative_processP18common_speculativeRK12common_batch", (common_speculative * s, const common_batch & b), (s, b))
// The drafter's own context: llama_memory_seq_rm throws only for that one ("mtp_seq_rm")
static llama_memory_t mtp_memory = nullptr;
extern "C" llama_context * llama_init_from_model(llama_model * m, llama_context_params p) {
    FIND(llama_init_from_model); auto * c = real(m, p);
    if (c && p.ctx_type == LLAMA_CONTEXT_TYPE_MTP) { mtp_memory = llama_get_memory(c); }
    return c;
}
extern "C" bool llama_memory_seq_rm(llama_memory_t m, llama_seq_id s, llama_pos a, llama_pos b) {
    FIND(llama_memory_seq_rm); if (m == mtp_memory && m) { DIRECT("mtp_seq_rm"); } return real(m, s, a, b);
}
